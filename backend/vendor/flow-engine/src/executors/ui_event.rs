//! 交互事件入口（`idaq-ui-event`，能力编号 64，显示族·入口方向）。
//!
//! 入 0 出 1：**不进轮询**，靠宿主 `flow_engine_emit(node_id, payload)` 把大屏上的
//! 一次点击/一次输入投进节点，节点把它归一成流程能判分支的消息后从端口 0 下发。
//! 这就是「画面 → 流程」的反向通道：显示族此前只有出口（value/chart/status/table/web），
//! 没有入口，按钮点了只能走前端自己的 state，进不了流程。
//!
//! 输出消息（下游按普通消息消费，`switch` 直接判 `event.eventType`）：
//!
//! ```text
//! {
//!   ui: { kind: "event" },
//!   event: { channel, component, eventType, ts },
//!   topic: "channel/component/eventType",   // 有 channel 才带
//!   params: {...},                          // 画面传上来的原始参数
//!   payload: {...}                          // 面板 payloadTemplate 展开后并入 params（params 优先）
//! }
//! ```
//!
//! 配置项：
//! - `channel`：事件通道（画面上多个组件发同一类事件时用来分流；空则不拼 topic）；
//! - `component`：组件 id（画面里的组件标识）；
//! - `eventType`：`click` / `change` / `confirm` / `input`，空则 `click`；
//! - `payloadTemplate`：事件负载骨架（对象或 JSON 字符串），值支持 `${payload.xxx}` 模板；
//!   画面真实传上来的同名字段覆盖模板值——模板给的是缺省，不是最终值。
//!
//! 入站消息里带 `channel` / `component` / `eventType` 时**以它为准**（画面知道自己是哪个
//! 组件，配置只是缺省），这样同一份流程可以被画面上的多个按钮复用。

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use super::db_common::expand_template;
use crate::error::{FlowError, FlowResult};

/// 允许的事件类型（面板选择的取值域）。
pub const EVENT_TYPES: &[&str] = &["click", "change", "confirm", "input"];
/// 事件类型缺省值。
pub const DEFAULT_EVENT_TYPE: &str = "click";

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- 纯函数（可单测）

fn config_text(node: &RuntimeNode, key: &str) -> String {
    node.config
        .get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// 从入站消息取一个字符串字段（只认非空字符串）。
fn text_field(msg: &Value, key: &str) -> Option<String> {
    msg.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 归一事件元信息：入站优先、配置兜底、类型缺省 `click` 且必须落在 [`EVENT_TYPES`] 内。
pub fn resolve_event(node: &RuntimeNode, msg: &Value) -> FlowResult<(String, String, String)> {
    let channel = text_field(msg, "channel").unwrap_or_else(|| config_text(node, "channel"));
    let component = text_field(msg, "component").unwrap_or_else(|| config_text(node, "component"));
    let event_type = text_field(msg, "eventType")
        .or_else(|| text_field(msg, "event"))
        .unwrap_or_else(|| {
            let configured = config_text(node, "eventType").to_ascii_lowercase();
            if configured.is_empty() {
                DEFAULT_EVENT_TYPE.to_string()
            } else {
                configured
            }
        })
        .to_ascii_lowercase();
    if !EVENT_TYPES.contains(&event_type.as_str()) {
        return Err(FlowError::Config(format!(
            "事件类型 {event_type} 不在取值域内（{}）；请在 eventType 里选一个",
            EVENT_TYPES.join(" / ")
        )));
    }
    Ok((channel, component, event_type))
}

/// 画面传上来的参数：优先 `params` 对象；没有就把整个入站对象当参数（去掉元信息键）。
pub fn incoming_params(msg: &Value) -> Map<String, Value> {
    if let Some(Value::Object(params)) = msg.get("params") {
        return params.clone();
    }
    let mut out = match msg {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    for key in ["channel", "component", "eventType", "event", "ui"] {
        out.remove(key);
    }
    out
}

/// 面板 `payloadTemplate`（对象或 JSON 字符串）→ 对象；无法解析时如实报错。
pub fn payload_template(node: &RuntimeNode) -> FlowResult<Map<String, Value>> {
    let raw = match node.config.get("payloadTemplate") {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(Map::new());
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(value) => value,
                Err(err) => {
                    return Err(FlowError::Config(format!(
                        "payloadTemplate 不是合法 JSON：{err}"
                    )))
                }
            }
        }
        Some(Value::Object(map)) => Value::Object(map.clone()),
        // 面板里存成数组/标量是真错配置：静默当空对象会让现场以为模板生效了。
        Some(Value::Null) | None => return Ok(Map::new()),
        Some(_) => {
            return Err(FlowError::Config(
                "payloadTemplate 必须是对象（键值对），当前是数组或标量".into(),
            ))
        }
    };
    match raw {
        Value::Object(map) => Ok(map),
        _ => Err(FlowError::Config(
            "payloadTemplate 必须是对象（键值对），当前是数组或标量".into(),
        )),
    }
}

/// 组装事件消息（纯函数：入参只决定输出）。
pub fn build_event_message(node: &RuntimeNode, msg: &Value) -> FlowResult<Value> {
    let (channel, component, event_type) = resolve_event(node, msg)?;
    let params = incoming_params(msg);

    // 模板展开：字符串值走 `${payload.xxx}`；非字符串原样（数字/布尔/嵌套结构不做文本拼接）。
    let mut payload = Map::new();
    for (key, value) in payload_template(node)? {
        let resolved = match value {
            Value::String(tpl) => Value::String(expand_template(&tpl, msg)),
            other => other,
        };
        payload.insert(key, resolved);
    }
    // 画面真实值覆盖模板缺省
    for (key, value) in &params {
        payload.insert(key.clone(), value.clone());
    }

    let mut out = Map::new();
    out.insert("ui".into(), json!({ "kind": "event" }));
    let mut event = Map::new();
    event.insert("channel".into(), json!(channel));
    event.insert("component".into(), json!(component));
    event.insert("eventType".into(), json!(event_type));
    event.insert("ts".into(), json!(now_ms()));
    out.insert("event".into(), Value::Object(event));
    if !channel.is_empty() {
        out.insert(
            "topic".into(),
            json!(format!("{channel}/{component}/{event_type}")),
        );
    }
    out.insert("params".into(), Value::Object(params));
    out.insert("payload".into(), Value::Object(payload));
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------- 执行体

pub struct UiEventExec;

#[async_trait]
impl NodeExecutor for UiEventExec {
    fn handles(&self) -> &'static str {
        "idaq-ui-event"
    }

    /// 事件入口是「源」：没有上游接线，靠宿主 emit 驱动——与 inject 同类。
    fn kind(&self) -> NodeKind {
        NodeKind::Inject
    }

    /// 无周期：事件来一条处理一条，绝不轮询（轮询会把一次点击变成一串）。
    fn io_period_ms(&self, _node: &RuntimeNode) -> Option<u64> {
        None
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let message = build_event_message(node, &payload)?;
        tracing::debug!(
            node = %node.id,
            event = %message.get("event").map(|e| e.to_string()).unwrap_or_default(),
            "flow ui event"
        );
        Ok(TransformOut::Value(message))
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let event = value.get("event")?;
        let event_type = event.get("eventType").and_then(Value::as_str).unwrap_or("?");
        let component = event.get("component").and_then(Value::as_str).unwrap_or("");
        if component.is_empty() {
            Some(format!("事件 {event_type} 已下发"))
        } else {
            Some(format!("事件 {event_type} @{component} 已下发"))
        }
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
            // 入 0 出 1：wires 只有 1 个端口（不含上游）
            id: "e1".into(),
            kind: NodeKind::Inject,
            wires: vec![Vec::new()],
            config,
            deps: HashMap::new(),
        }
    }

    fn exec() -> UiEventExec {
        UiEventExec
    }

    #[test]
    fn config_supplies_defaults_when_event_is_bare() {
        let out = build_event_message(
            &node(json!({
                "channel": "screen1",
                "component": "btn-start",
                "eventType": "Click",
                "payloadTemplate": {"cmd": "start", "line": "${payload.line}"}
            })),
            &json!({"line": "A"}),
        )
        .unwrap();
        assert_eq!(out["event"]["eventType"], "click", "配置值也要归一成小写");
        assert_eq!(out["event"]["component"], "btn-start");
        assert_eq!(out["topic"], "screen1/btn-start/click");
        assert_eq!(out["payload"]["cmd"], "start");
        assert_eq!(out["payload"]["line"], "A", "模板能读入站消息");
        assert_eq!(out["params"]["line"], "A");
        assert_eq!(out["ui"]["kind"], "event");
    }

    #[test]
    fn incoming_meta_wins_over_config() {
        let out = build_event_message(
            &node(json!({"channel": "cfg-ch", "component": "cfg-btn", "eventType": "click"})),
            &json!({"channel": "ui-ch", "component": "btn-9", "eventType": "change", "params": {"v": 3}}),
        )
        .unwrap();
        assert_eq!(out["event"]["channel"], "ui-ch");
        assert_eq!(out["event"]["component"], "btn-9");
        assert_eq!(out["event"]["eventType"], "change");
        assert_eq!(out["topic"], "ui-ch/btn-9/change");
        assert_eq!(out["payload"]["v"], 3);
    }

    #[test]
    fn params_override_template_values() {
        let out = build_event_message(
            &node(json!({"eventType": "confirm", "payloadTemplate": {"v": 0, "tag": "tpl"}})),
            &json!({"params": {"v": 9}}),
        )
        .unwrap();
        assert_eq!(out["payload"]["v"], 9, "画面真值覆盖模板缺省");
        assert_eq!(out["payload"]["tag"], "tpl", "模板独有键保留");
    }

    #[test]
    fn empty_event_type_defaults_to_click() {
        let out = build_event_message(&node(json!({})), &json!({"params": {}})).unwrap();
        assert_eq!(out["event"]["eventType"], DEFAULT_EVENT_TYPE);
        // 没有 channel 就不拼 topic（避免出现 "/btn/click" 这种假路径）
        assert!(out.get("topic").is_none());
    }

    #[test]
    fn unknown_event_type_is_a_config_error() {
        let err = build_event_message(&node(json!({"eventType": "dblclick"})), &json!({}))
            .expect_err("取值域外的事件类型必须报错");
        assert!(err.to_string().contains("click"));
    }

    #[test]
    fn broken_payload_template_is_a_config_error() {
        let err = build_event_message(&node(json!({"payloadTemplate": "{oops"})), &json!({}))
            .expect_err("模板非法必须报错");
        assert!(err.to_string().contains("payloadTemplate"));
    }

    #[test]
    fn non_object_template_is_rejected() {
        let err = build_event_message(&node(json!({"payloadTemplate": [1, 2]})), &json!({}))
            .expect_err("数组模板必须报错");
        assert!(err.to_string().contains("对象"));
    }

    #[test]
    fn transform_emits_single_port_message() {
        let out = exec()
            .transform(&node(json!({"component": "btn"})), json!({"params": {"a": 1}}))
            .unwrap();
        let TransformOut::Value(value) = out else {
            panic!("事件入口必须是单端口 Value 产出");
        };
        assert_eq!(value["ui"]["kind"], "event");
        assert_eq!(value["event"]["component"], "btn");
    }

    #[test]
    fn node_is_an_entry_without_period() {
        assert_eq!(exec().handles(), "idaq-ui-event");
        assert_eq!(exec().kind(), NodeKind::Inject);
        assert_eq!(exec().io_period_ms(&node(json!({}))), None);
    }

    #[test]
    fn status_text_names_event_and_component() {
        let out = TransformOut::Value(
            build_event_message(&node(json!({"component": "btn"})), &json!({"eventType": "input"}))
                .unwrap(),
        );
        assert_eq!(
            exec().success_status(&node(json!({})), &out).unwrap(),
            "事件 input @btn 已下发"
        );
    }
}