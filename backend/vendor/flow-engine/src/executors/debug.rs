//! 调试输出节点（idaq-debug）：汇节点，按配置从入站消息取值，产出调试观测（不路由下游）。
//!
//! 属性全量对齐 Node-RED 21-debug.js（用户「只能多不能少」）：
//! - `name`          节点显示名（引擎捕获用）
//! - `active`        bool 开关（按钮 toggle）；false → 不写调试侧栏（console/tostatus 照常，Node-RED 同款）
//! - `tosidebar`     bool 是否写调试侧栏捕获通道
//! - `console`       bool 是否输出到运行时日志
//! - `tostatus`      bool 是否写节点状态点
//! - `complete`      取值内容（msg 属性路径 / JSONata 表达式 / "true"=整条）
//! - `targetType`    msg / full / jsonata（complete 的类型，缺省从 complete 内嵌推断）
//! - `statusVal`     状态显示取值（属性路径 / JSONata 表达式）
//! - `statusType`    auto / msg / jsonata / counter
//!
//! 比 Node-RED 强：DebugMessage 带 flow_id（多流程隔离）、property 取值来源、msg_id 追踪；
//! 独立捕获通道 broadcast + 有界日志，可被 sidecar/云端订阅，不依赖编辑器 websocket。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use serde_json::Value;

use crate::error::{FlowError, FlowResult};
use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{DebugMeta, DebugStatusMeta, NodeExecutor, TransformOut};

/// 从任意 Value 取点路径（对齐 Node-RED RED.util.getMessageProperty 的 `a.b.c` 语义）。
fn get_at<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let path = path.strip_prefix("msg.").unwrap_or(path);
    if path.is_empty() {
        return Some(root);
    }
    let mut cur = root;
    for seg in path.split('.') {
        if seg.is_empty() {
            return None;
        }
        cur = cur.get(seg)?;
    }
    Some(cur)
}

/// 调试捕获长度上限默认值（对齐 Node-RED `RED.settings.debugMaxLength || 1000`，21-debug.js）。
pub const DEFAULT_DEBUG_MAX_LENGTH: usize = 1000;

/// 捕获长度上限：节点 `maxLength`（正数）> 环境变量 `IDAQCRAFT_DEBUG_MAX_LENGTH`（正数）> 1000。
pub fn debug_max_length(config: &serde_json::Map<String, Value>) -> usize {
    if let Some(n) = config.get("maxLength").and_then(Value::as_u64).filter(|n| *n > 0) {
        return n as usize;
    }
    static ENV_MAX: OnceLock<Option<usize>> = OnceLock::new();
    ENV_MAX
        .get_or_init(|| {
            std::env::var("IDAQCRAFT_DEBUG_MAX_LENGTH")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|n| *n > 0)
        })
        .unwrap_or(DEFAULT_DEBUG_MAX_LENGTH)
}

/// 对齐 Node-RED `RED.util.encodeObject`（maxLength 截断，递归）：
/// - 字符串超长 → 前 `max` 个字符 + `...`；
/// - 数组超长 → `{__enc__:true, type:"array", data:[前 max 项], length:原长度}`；
/// - 对象逐键递归，其它标量原样。
pub fn truncate_debug_value(value: Value, max: usize) -> Value {
    if max == 0 {
        return value;
    }
    match value {
        Value::String(s) => {
            if s.chars().count() > max {
                let head: String = s.chars().take(max).collect();
                Value::String(format!("{head}..."))
            } else {
                Value::String(s)
            }
        }
        Value::Array(items) => {
            let total = items.len();
            let mut truncated: Vec<Value> = items
                .into_iter()
                .map(|v| truncate_debug_value(v, max))
                .collect();
            if total > max {
                truncated.truncate(max);
                let mut m = serde_json::Map::new();
                m.insert("__enc__".into(), Value::Bool(true));
                m.insert("type".into(), Value::String("array".into()));
                m.insert("data".into(), Value::Array(truncated));
                m.insert("length".into(), Value::from(total));
                Value::Object(m)
            } else {
                Value::Array(truncated)
            }
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, truncate_debug_value(v, max)))
                .collect(),
        ),
        other => other,
    }
}

fn str_of(config: &Value, key: &str) -> String {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn bool_of(config: &Value, key: &str, default: bool) -> bool {
    config
        .get(key)
        .map(|v| match v {
            Value::Bool(b) => *b,
            Value::String(s) => s == "true",
            _ => default,
        })
        .unwrap_or(default)
}

/// 按完整配置求值出「调试值 + 取值来源 + 输出去向 meta」。
/// 纯函数，公开给测试与引擎对账。
pub fn prepare_debug(config: &Value, msg: &Value, flow_id: &str) -> FlowResult<(Value, String, DebugMeta)> {
    // ── 输出内容（Node-RED targetType + complete）──
    // targetType 优先；缺省时从 complete 内嵌推断（兼容早期 complete="full"/"jsonata" 写法）。
    let target_type = str_of(config, "targetType");
    let complete = str_of(config, "complete");
    let (value, property) = match target_type.as_str() {
        "full" => (msg.clone(), "full".into()),
        "jsonata" => {
            let expr = if complete.is_empty() { str_of(config, "expression") } else { complete.clone() };
            (crate::jsonata::eval_scoped(&expr, msg, "debug", flow_id)?, format!("jsonata:{expr}"))
        }
        "msg" | "" => {
            let path = if complete.is_empty() || complete == "false" {
                "payload".to_string()
            } else {
                complete.clone()
            };
            match path.as_str() {
                "true" => (msg.clone(), "full".into()),
                // 兼容内嵌写法：早期版本把 full/jsonata 直接塞在 complete
                "full" => (msg.clone(), "full".into()),
                "jsonata" => {
                    let expr = str_of(config, "expression");
                    (crate::jsonata::eval_scoped(&expr, msg, "debug", flow_id)?, format!("jsonata:{expr}"))
                }
                _ => (
                    get_at(msg, &path).cloned().unwrap_or(Value::Null),
                    format!("msg.{}", path.strip_prefix("msg.").unwrap_or(&path)),
                ),
            }
        }
        other => return Err(FlowError::Config(format!("debug targetType 未知：{other}"))),
    };

    // ── 输出去向（Node-RED tosidebar / console / tostatus + statusType/statusVal）──
    // Node-RED 21-debug.js：`active` 只关「调试侧栏输出」（active && tosidebar 才 sendDebug），
    // console 日志与 tostatus 状态点不受影响。
    let active = bool_of(config, "active", true);
    let to_sidebar = active && bool_of(config, "tosidebar", true);
    let console = bool_of(config, "console", false);
    let tostatus = bool_of(config, "tostatus", false);
    let status = if tostatus {
        let kind = {
            let k = str_of(config, "statusType");
            if k.is_empty() { "auto".to_string() } else { k }
        };
        // Node-RED: statusVal = n.statusVal || complete；complete 默认 "payload"。
        // 我们缺省先从 statusVal 取，空则回退 complete，再空则 "payload"。
        let status_val = {
            let v = str_of(config, "statusVal");
            if !v.is_empty() { v }
            else if !complete.is_empty() { complete.clone() }
            else { "payload".to_string() }
        };
        let status_text = match kind.as_str() {
            "counter" => String::new(), // 引擎按节点计数
            "auto" => {
                if complete == "true" || target_type == "full" {
                    plain_text(&msg.get("payload").cloned().unwrap_or(Value::Null))
                } else {
                    plain_text(&value)
                }
            }
            "jsonata" => plain_text(&crate::jsonata::eval_scoped(&status_val, msg, "debug", flow_id)?),
            "msg" | _ => plain_text(
                &get_at(msg, &status_val).cloned().unwrap_or(Value::Null),
            ),
        };
        // Node-RED: auto 且 msg.error → 红点，文案取 msg.error.message（不是调试值）。
        let error_text = if kind == "auto" {
            msg.get("error").and_then(|e| {
                e.get("message")
                    .and_then(|m| m.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| Some(plain_text(e)))
            })
        } else {
            None
        };
        // Node-RED: auto 且 msg.status → (fill, shape, text) 覆盖，shape 缺省 ring。
        // 顺序在 error 之后，因此能覆盖红点（修掉原先 error 优先跳过 override 的 bug）。
        let status_override = if kind == "auto" {
            msg.get("status").and_then(|s| s.as_object()).map(|o| {
                (
                    s_of_obj(o, "fill", "grey"),
                    s_of_obj(o, "shape", "ring"),
                    s_of_obj(o, "text", ""),
                )
            })
        } else {
            None
        };
        Some(DebugStatusMeta {
            kind,
            // 32 字截断（Node-RED debugStatusLength 默认 32，超长 ...）。
            text: truncate_status(status_text),
            error_text,
            status_override,
        })
    } else {
        None
    };

    Ok((
        value,
        property,
        DebugMeta {
            to_sidebar,
            console,
            status,
        },
    ))
}

fn s_of_obj(o: &serde_json::Map<String, Value>, key: &str, default: &str) -> String {
    o.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or(default)
        .to_string()
}

/// 状态文案截断（Node-RED: debugStatusLength 默认 32，超长截前 32 加 ...）。
fn truncate_status(text: String) -> String {
    const MAX: usize = 32;
    if text.chars().count() > MAX {
        let head: String = text.chars().take(MAX).collect();
        format!("{head}...")
    } else {
        text
    }
}

/// 状态文案：字符串直出，其余走紧凑 JSON（对齐 Node-RED util.inspect 的可读方向）。
fn plain_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

pub struct DebugExec;

#[async_trait]
impl NodeExecutor for DebugExec {
    fn handles(&self) -> &'static str {
        "idaq-debug"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Debug
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        // Node-RED 21-debug.js:141：忽略由本节点自己发出的状态消息（msg.status.source.id === 本节点），
        // 否则「status 节点 → debug」这类链路会自己触发自己（回环/刷屏）。三个去向一律不写。
        let self_status = payload
            .get("status")
            .and_then(|s| s.get("source"))
            .and_then(|s| s.get("id"))
            .and_then(Value::as_str)
            == Some(node.id.as_str());
        if self_status {
            return Ok(TransformOut::Debug {
                value: Value::Null,
                property: String::new(),
                meta: DebugMeta { to_sidebar: false, console: false, status: None },
            });
        }
        let config = Value::Object(node.config.clone());
        let flow_id = node.config.get("__flow_id__").and_then(|v| v.as_str()).unwrap_or("default");
        let (value, property, meta) = prepare_debug(&config, &payload, flow_id)?;
        Ok(TransformOut::Debug {
            value,
            property,
            meta,
        })
    }
}

pub fn executor() -> Arc<dyn NodeExecutor> {
    Arc::new(DebugExec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(config: serde_json::Map<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "dbg".into(),
            kind: NodeKind::Debug,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    fn cfg(pairs: Vec<(&str, Value)>) -> serde_json::Map<String, Value> {
        pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
    }

    fn out(n: &RuntimeNode, msg: Value) -> TransformOut {
        DebugExec.transform(n, msg).unwrap()
    }

    #[test]
    fn toggle_off_stops_sidebar_but_keeps_console_and_status() {
        // Node-RED：active=false 只停侧栏输出；console 日志、tostatus 状态点照常。
        let n = node(cfg(vec![
            ("active", json!(false)),
            ("console", json!(true)),
            ("tostatus", json!(true)),
            ("statusType", json!("auto")),
        ]));
        match out(&n, json!({"payload": 5})) {
            TransformOut::Debug { value, meta, .. } => {
                assert_eq!(value, json!(5));
                assert!(!meta.to_sidebar, "active=false 不应写调试侧栏");
                assert!(meta.console, "active 不影响 console 日志");
                assert!(meta.status.is_some(), "active 不影响 tostatus 状态点");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn default_outputs_payload_to_sidebar_only() {
        let n = node(cfg(vec![]));
        assert_eq!(
            out(&n, json!({"payload": {"t": 23}, "topic": "a"})),
            TransformOut::Debug {
                value: json!({"t": 23}),
                property: "msg.payload".into(),
                meta: DebugMeta { to_sidebar: true, console: false, status: None },
            }
        );
    }

    #[test]
    fn target_type_msg_path_full_jsonata() {
        // targetType=msg + 属性路径
        let n = node(cfg(vec![("targetType", json!("msg")), ("complete", json!("payload.temp"))]));
        match out(&n, json!({"payload": {"temp": 31}})) {
            TransformOut::Debug { value, property, .. } => {
                assert_eq!(value, json!(31));
                assert_eq!(property, "msg.payload.temp");
            }
            other => panic!("unexpected {other:?}"),
        }
        // targetType=full
        let n = node(cfg(vec![("targetType", json!("full"))]));
        match out(&n, json!({"payload": 1, "topic": "x"})) {
            TransformOut::Debug { value, property, .. } => {
                assert_eq!(value, json!({"payload": 1, "topic": "x"}));
                assert_eq!(property, "full");
            }
            other => panic!("unexpected {other:?}"),
        }
        // targetType=jsonata
        let n = node(cfg(vec![("targetType", json!("jsonata")), ("complete", json!("payload.temp * 2"))]));
        match out(&n, json!({"payload": {"temp": 21}})) {
            TransformOut::Debug { value, property, .. } => {
                assert_eq!(value, json!(42));
                assert_eq!(property, "jsonata:payload.temp * 2");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn console_and_tosidebar_flags() {
        let n = node(cfg(vec![("tosidebar", json!(false)), ("console", json!(true))]));
        match out(&n, json!({"payload": 7})) {
            TransformOut::Debug { meta, .. } => {
                assert!(!meta.to_sidebar);
                assert!(meta.console);
                assert!(meta.status.is_none());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn tostatus_auto_msg_counter() {
        // auto：取调试值文案 + msg.error 红点
        let n = node(cfg(vec![("tostatus", json!(true)), ("statusType", json!("auto"))]));
        match out(&n, json!({"payload": "hello", "error": {"message": "boom"}})) {
            TransformOut::Debug { meta, .. } => {
                let st = meta.status.unwrap();
                assert_eq!(st.kind, "auto");
                assert_eq!(st.text, "hello");
                assert_eq!(st.error_text.as_deref(), Some("boom"));
            }
            other => panic!("unexpected {other:?}"),
        }
        // msg：按 statusVal 取属性
        let n = node(cfg(vec![
            ("tostatus", json!(true)),
            ("statusType", json!("msg")),
            ("statusVal", json!("payload.code")),
        ]));
        match out(&n, json!({"payload": {"code": 500}})) {
            TransformOut::Debug { meta, .. } => {
                let st = meta.status.unwrap();
                assert_eq!(st.kind, "msg");
                assert_eq!(st.text, "500");
            }
            other => panic!("unexpected {other:?}"),
        }
        // counter：文案空，由引擎计数
        let n = node(cfg(vec![("tostatus", json!(true)), ("statusType", json!("counter"))]));
        match out(&n, json!({"payload": 1})) {
            TransformOut::Debug { meta, .. } => assert_eq!(meta.status.unwrap().kind, "counter"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn tostatus_jsonata_and_status_override() {
        let n = node(cfg(vec![
            ("tostatus", json!(true)),
            ("statusType", json!("jsonata")),
            ("statusVal", json!("$string(payload.temp) & '°C'")),
        ]));
        match out(&n, json!({"payload": {"temp": 26}})) {
            TransformOut::Debug { meta, .. } => assert_eq!(meta.status.unwrap().text, "26°C"),
            other => panic!("unexpected {other:?}"),
        }
        let n = node(cfg(vec![("tostatus", json!(true)), ("statusType", json!("auto"))]));
        match out(&n, json!({"payload": 1, "status": {"fill": "yellow", "text": "warn"}})) {
            TransformOut::Debug { meta, .. } => {
                assert_eq!(
                    meta.status.unwrap().status_override,
                    Some(("yellow".into(), "ring".into(), "warn".into()))
                );
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    /// P2（2026-12-18，对齐 Node-RED 21-debug）：statusVal 缺省回退 complete/payload；
    /// auto+msg.error 文案取 error.message；32 字截断；msg.status 含 shape 且能覆盖 error。
    #[test]
    fn status_val_defaults_and_error_message_and_truncation() {
        // statusType=msg 不填 statusVal → 回退 complete（默认 payload）
        let n = node(cfg(vec![("tostatus", json!(true)), ("statusType", json!("msg"))]));
        match out(&n, json!({"payload": "PV"})) {
            TransformOut::Debug { meta, .. } => assert_eq!(meta.status.unwrap().text, "PV"),
            other => panic!("unexpected {other:?}"),
        }
        // statusType=msg，statusVal 空但 complete 指定路径 → 回退 complete
        let n = node(cfg(vec![
            ("tostatus", json!(true)),
            ("statusType", json!("msg")),
            ("complete", json!("payload.temp")),
        ]));
        match out(&n, json!({"payload": {"temp": 27}})) {
            TransformOut::Debug { meta, .. } => assert_eq!(meta.status.unwrap().text, "27"),
            other => panic!("unexpected {other:?}"),
        }
        // 32 字截断（超长加 ...，按字符数）
        let long = "x".repeat(50);
        let n = node(cfg(vec![("tostatus", json!(true)), ("statusType", json!("msg")), ("statusVal", json!("payload"))]));
        match out(&n, json!({"payload": long})) {
            TransformOut::Debug { meta, .. } => {
                let t = meta.status.unwrap().text;
                assert_eq!(t.chars().count(), 35); // 32 + "..."
                assert!(t.ends_with("..."));
            }
            other => panic!("unexpected {other:?}"),
        }
        // auto + msg.error.message（非输出值）
        let n = node(cfg(vec![("tostatus", json!(true)), ("statusType", json!("auto"))]));
        match out(&n, json!({"payload": "输出值", "error": {"message": "故障码E1"}})) {
            TransformOut::Debug { meta, .. } => {
                assert_eq!(meta.status.unwrap().error_text.as_deref(), Some("故障码E1"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn status_override_with_shape_can_override_error() {
        // msg.status 在 auto 下带 shape=dot，且能覆盖 error（引擎按 error→status 顺序合成）
        let n = node(cfg(vec![("tostatus", json!(true)), ("statusType", json!("auto"))]));
        match out(&n, json!({
            "payload": "x",
            "error": {"message": "boom"},
            "status": {"fill": "yellow", "shape": "dot", "text": "注意"}
        })) {
            TransformOut::Debug { meta, .. } => {
                let st = meta.status.unwrap();
                assert_eq!(st.status_override, Some(("yellow".into(), "dot".into(), "注意".into())));
                assert_eq!(st.error_text.as_deref(), Some("boom")); // 两者都在，顺序由引擎合成
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn missing_property_is_null_and_invalid_jsonata_errors() {
        let n = node(cfg(vec![("complete", json!("payload.missing"))]));
        match out(&n, json!({"payload": {}})) {
            TransformOut::Debug { value, .. } => assert_eq!(value, Value::Null),
            other => panic!("unexpected {other:?}"),
        }
        let n = node(cfg(vec![("targetType", json!("jsonata")), ("complete", Value::String("payload.[".into()))]));
        assert!(DebugExec.transform(&n, json!({})).is_err());
    }

    #[test]
    fn ignores_status_messages_from_itself() {
        // Node-RED 21-debug.js:141：msg.status.source.id === 本节点 → 直接忽略（三个去向都不写）
        let n = node(cfg(vec![
            ("tostatus", json!(true)),
            ("console", json!(true)),
            ("tosidebar", json!(true)),
        ]));
        match out(&n, json!({"payload": "self", "status": {"source": {"id": "dbg"}}})) {
            TransformOut::Debug { value, meta, .. } => {
                assert_eq!(value, Value::Null);
                assert!(!meta.to_sidebar, "自身状态消息不应写调试侧栏");
                assert!(!meta.console, "自身状态消息不应写运行时日志");
                assert!(meta.status.is_none(), "自身状态消息不应写节点状态");
            }
            other => panic!("unexpected {other:?}"),
        }
        // 别的节点发出的状态消息照常处理（不会被误杀）
        match out(&n, json!({"payload": "other", "status": {"source": {"id": "other-node"}}})) {
            TransformOut::Debug { value, meta, .. } => {
                assert_eq!(value, json!("other"));
                assert!(meta.to_sidebar);
                assert!(meta.status.is_some());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn truncates_long_strings_and_arrays_like_node_red() {
        // 字符串超长 → 前 max 个字符 + "..."（字符数而非字节数）
        let long = "字".repeat(1500);
        let out = truncate_debug_value(json!(long), DEFAULT_DEBUG_MAX_LENGTH);
        let s = out.as_str().unwrap();
        assert_eq!(s.chars().count(), DEFAULT_DEBUG_MAX_LENGTH + 3);
        assert!(s.ends_with("..."));
        // 未超长原样
        assert_eq!(truncate_debug_value(json!("ok"), DEFAULT_DEBUG_MAX_LENGTH), json!("ok"));
        // 数组超长 → {__enc__, type:"array", data, length}，元素自身也递归截断
        let arr: Vec<Value> = (0..1005).map(|i| json!(i)).collect();
        match truncate_debug_value(Value::Array(arr), DEFAULT_DEBUG_MAX_LENGTH) {
            Value::Object(m) => {
                assert_eq!(m.get("__enc__"), Some(&json!(true)));
                assert_eq!(m.get("type"), Some(&json!("array")));
                assert_eq!(m.get("length"), Some(&json!(1005)));
                assert_eq!(m.get("data").and_then(Value::as_array).map(Vec::len), Some(1000));
            }
            other => panic!("unexpected {other:?}"),
        }
        // 对象逐键递归
        let v = truncate_debug_value(json!({"a": {"b": "x".repeat(20)}, "n": 1}), 10);
        assert_eq!(v["a"]["b"], json!("xxxxxxxxxx..."));
        assert_eq!(v["n"], json!(1));
        // 节点级 maxLength 优先，非法值（0/非数字）回退默认
        assert_eq!(debug_max_length(&cfg(vec![("maxLength", json!(64))])), 64);
        assert_eq!(debug_max_length(&cfg(vec![("maxLength", json!(0))])), DEFAULT_DEBUG_MAX_LENGTH);
        assert_eq!(debug_max_length(&cfg(vec![("maxLength", json!("x"))])), DEFAULT_DEBUG_MAX_LENGTH);
    }
}
