//! 缓存命令执行体（`idaq-redis-cmd`，能力编号 54）。
//!
//! 一条消息进来 → 按配置拼出一条 Redis 命令 → 执行 → 出结果消息。消息形状：
//!
//! ```text
//! { payload（原样保留）, engine:"redis", command, key, result, value, elapsedMs }
//! ```
//!
//! `payload` **保留进入时的内容**：命令节点的结果放在 `result`/`value`，下游要结果就绑
//! `$.value`。这样「写缓存后继续用同一份数据」的链路不会被打断——命令节点不该吃掉数据。
//!
//! 配置项：
//! - `command`：命令名（白名单，见驱动层 `ALLOWED_COMMANDS`；不含 FLUSHALL/CONFIG/SHUTDOWN/KEYS）；
//! - `key`：键名模板，支持 `${payload.device}`；`PING`/`DBSIZE` 留空；
//! - `valuePath`：值从消息哪个路径取（缺省 `payload`）；
//! - `value`：静态值，留空则用 `valuePath`；填 JSON 数组即展开成多个参数
//!   （`HSET` 填 `["field","v"]`、`LRANGE` 填 `[0,-1]`）；
//! - `ttl`：过期秒数，0 = 不设。只对 `SET`/`SETNX` 生效——其余命令要过期请显式用 `EXPIRE`，
//!   这里报配置错误而不是悄悄忽略；
//! - `resultShape`：`value`（缺省，尽量压成标量）/ `raw`（保留 RESP 结构与类型）。
//!
//! 命令参数的组装规则是显式白名单而非「有什么塞什么」：`GET`/`INCR`/`TTL` 这类只吃键的
//! 命令即使 `valuePath` 取到了值也不追加，否则 `GET k v` 会被服务端当语法错、`LRANGE` 之类
//! 会被改语义。宁可报错，也不让配置静默改变命令含义。
//!
//! 重试：连接类错误按配置节点 `options` 的 `retryAttempts`/`retryBaseMs` 退避（同 51–53）。

use async_trait::async_trait;
use serde_json::Value;

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

#[cfg(feature = "datasource-cache")]
use serde_json::{json, Map};

#[cfg(feature = "datasource-cache")]
use super::db_common::{
    db_config, expand_template, fail_after_retry, path_get, timeout_of, with_retry, RetryPolicy,
};

/// 不需要键的命令（键栏应留空）。
#[cfg(feature = "datasource-cache")]
pub(crate) const NO_KEY: &[&str] = &["PING", "DBSIZE"];

/// 只吃键、不吃值参数的命令。
#[cfg(feature = "datasource-cache")]
pub(crate) const KEY_ONLY: &[&str] = &[
    "GET", "DEL", "EXISTS", "INCR", "DECR", "TTL", "PTTL", "HGETALL", "HLEN", "LLEN", "SMEMBERS",
    "TYPE",
];

pub struct RedisCmdExec;

// ---------------------------------------------------------------- 纯函数（可单测）

/// 静态 `value` 或消息路径取值 → 参数列表。对象按紧凑 JSON 文本传入。
#[cfg(feature = "datasource-cache")]
fn flatten_args(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Null => {}
        Value::Array(items) => {
            for item in items {
                flatten_args(item, out);
            }
        }
        Value::String(s) => out.push(s.clone()),
        Value::Bool(b) => out.push(b.to_string()),
        Value::Number(n) => out.push(n.to_string()),
        // 对象：紧凑 JSON。HSET/LPUSH 传结构体是常见需求，序列化后当单个参数。
        other => out.push(other.to_string()),
    }
}

/// 静态 `value` 若写成 JSON（以 `{`/`[`/`"` 开头）就按 JSON 解析，否则当纯字符串。
/// 这样 `["field","v"]` 能展开成两个参数，而 `hello` 不会被当成非法 JSON 报错。
#[cfg(feature = "datasource-cache")]
fn parse_maybe_json(text: &str) -> Value {
    let trimmed = text.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') || trimmed.starts_with('"') {
        if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
            return value;
        }
    }
    Value::String(trimmed.to_string())
}

#[cfg(feature = "datasource-cache")]
fn value_args(node: &RuntimeNode, msg: &Value) -> Vec<String> {
    let raw = node.config.get("value");
    let resolved = match raw {
        // 面板里填了非空静态值 → 用它
        Some(Value::String(s)) if !s.trim().is_empty() => parse_maybe_json(s),
        Some(Value::Null) | Some(Value::String(_)) | None => {
            let path = node
                .config
                .get("valuePath")
                .and_then(Value::as_str)
                .unwrap_or("payload");
            path_get(msg, path)
        }
        // 面板保存的形态可能已经是真 JSON（非字符串）
        Some(other) => other.clone(),
    };
    let mut out = Vec::new();
    flatten_args(&resolved, &mut out);
    out
}

/// 按配置拼出最终命令参数（首个元素是命令名本身）。
#[cfg(feature = "datasource-cache")]
pub(crate) fn argv_of(node: &RuntimeNode, msg: &Value) -> FlowResult<Vec<String>> {
    let command = node
        .config
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("PING")
        .trim()
        .to_ascii_uppercase();
    if command.is_empty() {
        return Err(FlowError::Config("缓存命令为空：请在 command 里填命令名".into()));
    }
    if !db_driver::redis::is_allowed(&command) {
        return Err(FlowError::Config(format!(
            "缓存命令 {command} 不在白名单内（为安全起见不含 FLUSHALL/CONFIG/SHUTDOWN/KEYS）"
        )));
    }

    let template = node
        .config
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or("");
    let key = expand_template(template, msg).trim().to_string();
    if !NO_KEY.contains(&command.as_str()) && key.is_empty() {
        return Err(FlowError::Config(format!(
            "{command} 需要键名：请在 key 里填（支持 ${{payload.xxx}} 模板）"
        )));
    }

    let ttl = node.config.get("ttl").and_then(Value::as_u64).unwrap_or(0);
    let values = if KEY_ONLY.contains(&command.as_str()) {
        Vec::new()
    } else {
        value_args(node, msg)
    };

    let mut argv: Vec<String> = Vec::with_capacity(values.len() + 3);
    if ttl > 0 {
        match command.as_str() {
            "SET" => {
                if values.is_empty() {
                    return Err(FlowError::Config(
                        "SET 需要值：请填 value，或让 valuePath 指向消息里的值".into(),
                    ));
                }
                // SETEX key seconds value —— 比 SET 多一次往返但语义单一，不会漏掉过期。
                argv.push("SETEX".into());
                argv.push(key);
                argv.push(ttl.to_string());
                argv.extend(values);
                return Ok(argv);
            }
            "SETNX" => {
                if values.is_empty() {
                    return Err(FlowError::Config(
                        "SETNX 需要值：请填 value，或让 valuePath 指向消息里的值".into(),
                    ));
                }
                // SETNX 本身不支持过期；用等价的 SET key val NX EX ttl，语义不变且原子。
                argv.push("SET".into());
                argv.push(key);
                argv.extend(values);
                argv.push("NX".into());
                argv.push("EX".into());
                argv.push(ttl.to_string());
                return Ok(argv);
            }
            _ => {
                return Err(FlowError::Config(format!(
                    "{command} 不支持 ttl：过期请单独用 EXPIRE 命令设置，避免 ttl 配了不生效"
                )))
            }
        }
    }

    argv.push(command.clone());
    if !NO_KEY.contains(&command.as_str()) {
        argv.push(key);
    }
    argv.extend(values);
    Ok(argv)
}

/// `resultShape=value`：尽量把结果压成标量。Nil → null；单元素数组 → 首元素；其余原样。
#[cfg(feature = "datasource-cache")]
pub(crate) fn compress_result(raw: &Value, shape: &str) -> Value {
    if shape == "raw" {
        return raw.clone();
    }
    match raw {
        Value::Array(items) if items.len() == 1 => items[0].clone(),
        other => other.clone(),
    }
}

// ---------------------------------------------------------------- 执行体

#[async_trait]
impl NodeExecutor for RedisCmdExec {
    fn handles(&self) -> &'static str {
        "idaq-redis-cmd"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    /// 同步入口不做 IO：缓存命令必须走异步入口，否则会被当成恒等透传。
    fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
        Err(FlowError::Config(
            "缓存命令为异步执行体，只能经异步入口调用".into(),
        ))
    }

    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        #[cfg(feature = "datasource-cache")]
        {
            let argv = argv_of(node, &payload)?;
            let cfg = db_config(node)?;
            let timeout = timeout_of(node);
            let policy = RetryPolicy::of(&cfg);
            let shape = node
                .config
                .get("resultShape")
                .and_then(Value::as_str)
                .unwrap_or("value")
                .trim()
                .to_ascii_lowercase();
            let on_error = node
                .config
                .get("onError")
                .and_then(Value::as_str)
                .unwrap_or("raise")
                .trim()
                .to_ascii_lowercase();

            let started = std::time::Instant::now();
            let raw = match with_retry(policy, || {
                db_driver::redis_command(&cfg, &argv, timeout)
            })
            .await
            {
                Ok(value) => value,
                Err(failure) => {
                    let message = fail_after_retry(failure).to_string();
                    if on_error == "drop" {
                        tracing::warn!(node = %node.id, error = %message, "flow redis command dropped");
                        return Ok(TransformOut::Drop(message));
                    }
                    return Err(FlowError::Config(message));
                }
            };
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let value = compress_result(&raw, &shape);
            let command = argv.first().cloned().unwrap_or_default();
            let key = argv.get(1).cloned().unwrap_or_default();

            let mut out = match payload {
                Value::Object(map) => map,
                _ => Map::new(),
            };
            out.insert("engine".into(), json!("redis"));
            out.insert("command".into(), json!(command));
            out.insert("key".into(), json!(key));
            out.insert("result".into(), raw);
            out.insert("value".into(), value);
            out.insert("elapsedMs".into(), json!(elapsed_ms));
            Ok(TransformOut::Value(Value::Object(out)))
        }
        #[cfg(not(feature = "datasource-cache"))]
        {
            let _ = (node, payload);
            Err(FlowError::Config(
                "当前构建未启用缓存命令执行体（datasource-cache）".into(),
            ))
        }
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let command = value.get("command").and_then(Value::as_str).unwrap_or("CMD");
        let key = value.get("key").and_then(Value::as_str).unwrap_or("");
        let elapsed = value.get("elapsedMs").and_then(Value::as_u64).unwrap_or(0);
        if key.is_empty() {
            Some(format!("{command} 成功 · {elapsed}ms"))
        } else {
            Some(format!("{command} {key} 成功 · {elapsed}ms"))
        }
    }
}

#[cfg(all(test, feature = "datasource-cache"))]
mod tests {
    use super::*;
    use crate::graph::NodeKind;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(config: Value) -> RuntimeNode {
        let config = match config {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        RuntimeNode {
            id: "r1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::from_iter([(
                "cfg-1".to_string(),
                Map::from_iter([
                    ("dbType".to_string(), json!("redis")),
                    ("host".to_string(), json!("127.0.0.1")),
                    ("port".to_string(), json!(6379)),
                    ("database".to_string(), json!("0")),
                ]),
            )]),
        }
    }

    #[test]
    fn argv_puts_command_key_then_value() {
        let n = node(json!({"command": "set", "key": "meter:${payload.device}", "valuePath": "payload.v"}));
        let argv = argv_of(&n, &json!({"payload": {"device": "D1", "v": 21.5}})).unwrap();
        assert_eq!(argv, vec!["SET", "meter:D1", "21.5"]);
    }

    #[test]
    fn key_only_commands_never_take_value_args() {
        let n = node(json!({"command": "GET", "key": "k1", "valuePath": "payload"}));
        let argv = argv_of(&n, &json!({"payload": {"a": 1}})).unwrap();
        assert_eq!(argv, vec!["GET", "k1"], "GET 不吃值参数，否则命令语义被改写");
    }

    #[test]
    fn array_value_expands_into_multiple_args() {
        let n = node(json!({"command": "HSET", "key": "h", "value": "[\"field\",\"v\"]"}));
        let argv = argv_of(&n, &json!({})).unwrap();
        assert_eq!(argv, vec!["HSET", "h", "field", "v"]);

        let n = node(json!({"command": "LPUSH", "key": "q", "valuePath": "payload.items"}));
        let argv = argv_of(&n, &json!({"payload": {"items": [1, 2]}})).unwrap();
        assert_eq!(argv, vec!["LPUSH", "q", "1", "2"]);
    }

    #[test]
    fn ttl_rewrites_set_into_setex_and_rejects_others() {
        let n = node(json!({"command": "SET", "key": "k", "value": "v", "ttl": 30}));
        assert_eq!(argv_of(&n, &json!({})).unwrap(), vec!["SETEX", "k", "30", "v"]);

        let n = node(json!({"command": "SETNX", "key": "k", "value": "v", "ttl": 30}));
        assert_eq!(
            argv_of(&n, &json!({})).unwrap(),
            vec!["SET", "k", "v", "NX", "EX", "30"]
        );

        let n = node(json!({"command": "GET", "key": "k", "ttl": 30}));
        let err = argv_of(&n, &json!({})).expect_err("GET 不支持 ttl，必须报错而不是静默忽略");
        assert!(err.to_string().contains("EXPIRE"), "错误应指明替代做法: {err}");
    }

    #[test]
    fn missing_key_and_denied_command_are_config_errors() {
        let n = node(json!({"command": "GET"}));
        assert!(argv_of(&n, &json!({})).is_err(), "GET 缺键必须报错");

        let n = node(json!({"command": "PING"}));
        assert_eq!(argv_of(&n, &json!({})).unwrap(), vec!["PING"], "PING 不需要键");

        let n = node(json!({"command": "FLUSHALL"}));
        let err = argv_of(&n, &json!({})).expect_err("危险命令必须在节点层就拒绝");
        assert!(err.to_string().contains("白名单"), "错误应说明白名单: {err}");
    }

    #[test]
    fn result_shape_compresses_single_element_array() {
        assert_eq!(compress_result(&json!(["v"]), "value"), json!("v"));
        assert_eq!(compress_result(&json!(["v"]), "raw"), json!(["v"]));
        assert_eq!(compress_result(&json!({"a": 1}), "value"), json!({"a": 1}));
        assert_eq!(compress_result(&Value::Null, "value"), Value::Null);
    }

    #[test]
    fn static_value_wins_over_message_path() {
        let n = node(json!({"command": "SET", "key": "k", "value": "static", "valuePath": "payload.v"}));
        assert_eq!(
            argv_of(&n, &json!({"payload": {"v": "frommsg"}})).unwrap(),
            vec!["SET", "k", "static"]
        );
    }
}