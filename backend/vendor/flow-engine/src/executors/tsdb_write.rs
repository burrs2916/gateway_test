//! 时序库写入执行体（`idaq-tsdb-write`，能力编号 53）。
//!
//! 一条消息进来 → 折成一到多个测点 → 按库型与协议写出 → 出一条结果消息。消息形状：
//!
//! ```text
//! { payload: {measurement, points, precision}, engine, points, elapsedMs, written: true }
//! ```
//!
//! 配置项：
//! - `db`：配置节点引用（`idaq-db-config`，与 51/52 同一个配置节点）；
//! - `protocol`：`line`（缺省，InfluxDB / GreptimeDB 行协议）/ `sql`（ClickHouse 多值 INSERT）；
//! - `measurement`：测点名模板，支持 `${payload.device}` 取消息路径；
//! - `tags`：JSON 对象，值以 `$.` 开头即视为消息路径（`$.payload.device`），否则当字面量；
//! - `fields`：JSON 对象，值以 `$.` 开头即消息路径，否则字面量；**留空时从 payload 推导**
//!   （对象 → 1 点；对象数组 → 每元素一点）；
//! - `tsMode`：`msg`（缺省，取消息时间）/ `now` / `fixed`；
//! - `tsColumn`：`tsMode=msg` 时从消息哪个字段取时间戳（缺省依次试 `ts`/`timestamp`/`time`）；
//! - `tsValue`：`tsMode=fixed` 的固定时间戳（epoch 秒/毫秒、RFC3339 或 `YYYY-MM-DD HH:MM:SS`）；
//! - `precision`：`ns`/`us`/`ms`（缺省）/`s`，只影响行协议时间戳单位；
//! - `timeout`：单次尝试超时（毫秒，缺省 15s）；
//! - `onError`：`raise`（缺省，报错进 catch）/ `drop`（丢弃消息、状态转黄）。
//!
//! 两点说明（避免「配了不生效」）：
//! 1. `protocol` 与库型必须相容——ClickHouse 不认行协议，InfluxDB/GreptimeDB 不认 SQL，
//!    配错立刻报配置错误而不是写失败后才猜；
//! 2. ClickHouse 的目标时间列名固定为 `ts`（行协议没有列名概念，两条通路共用一份点结构）。
//!
//! 重试：连接类错误按配置节点 `options` 的 `retryAttempts`/`retryBaseMs` 退避重试（同 51/52）。
//! feature 分档：`datasource-sql` 关闭时执行体仍注册（否则会被判 Unsupported），执行一律返回
//! 显式错误——绝不透传伪装成功。

use async_trait::async_trait;
use serde_json::Value;

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

#[cfg(feature = "datasource-sql")]
use serde_json::Map;

#[cfg(feature = "datasource-sql")]
use db_driver::{DatabaseType, FieldValue, LinePoint, Precision};

#[cfg(feature = "datasource-sql")]
use super::db_common::{
    db_config, expand_template, fail_after_retry, path_get, scalar_text_of as scalar_text,
    timeout_of, with_retry, RetryPolicy,
};

/// `measurement` 留空时的测点名：宁可写进一个通用测点，也不静默改用户输入。
#[cfg(feature = "datasource-sql")]
pub(crate) const DEFAULT_MEASUREMENT: &str = "points";

pub struct TsdbWriteExec;

// ---------------------------------------------------------------- 纯函数（可单测）

/// 配置里的 JSON 对象字段：既吃对象（面板保存的形态），也吃 JSON 字符串（手填的形态）。
#[cfg(feature = "datasource-sql")]
fn json_object(node: &RuntimeNode, key: &str) -> FlowResult<Option<Map<String, Value>>> {
    let Some(raw) = node.config.get(key) else {
        return Ok(None);
    };
    match raw {
        Value::Object(map) if map.is_empty() => Ok(None),
        Value::Object(map) => Ok(Some(map.clone())),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => match serde_json::from_str::<Value>(s.trim()) {
            Ok(Value::Object(m)) if !m.is_empty() => Ok(Some(m)),
            Ok(Value::Object(_)) => Ok(None),
            _ => Err(FlowError::Config(format!(
                "{key} 不是合法的 JSON 对象：{}",
                s.trim()
            ))),
        },
        _ => Err(FlowError::Config(format!("{key} 必须是 JSON 对象"))),
    }
}

/// 值 → 行协议字段。对象/数组/Null 不是标量，返回 None 由调用方决定报错还是跳过。
#[cfg(feature = "datasource-sql")]
fn to_field(value: &Value) -> Option<FieldValue> {
    match value {
        Value::Bool(b) => Some(FieldValue::Bool(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(FieldValue::Int(i))
            } else if let Some(u) = n.as_u64() {
                Some(FieldValue::UInt(u))
            } else {
                n.as_f64().map(FieldValue::Float)
            }
        }
        Value::String(s) => Some(FieldValue::Str(s.clone())),
        _ => None,
    }
}

/// 字段表达式：`$.` 前缀按消息路径取真值，其余当字面量。取不到或非标量 → 配置错误。
#[cfg(feature = "datasource-sql")]
fn field_value(expr: &Value, msg: &Value) -> FlowResult<FieldValue> {
    match expr {
        Value::String(s) if s.trim_start().starts_with("$.") => {
            let path = s.trim();
            let got = path_get(msg, path);
            to_field(&got).ok_or_else(|| {
                FlowError::Config(format!("字段表达式 {path} 在消息里取不到标量值"))
            })
        }
        other => to_field(other)
            .ok_or_else(|| FlowError::Config(format!("字段值不是标量：{other}"))),
    }
}

/// 标签集合：行协议要求标签是字符串，数字/布尔按文本写。
#[cfg(feature = "datasource-sql")]
fn tags_of(node: &RuntimeNode, msg: &Value) -> FlowResult<Vec<(String, String)>> {
    let Some(map) = json_object(node, "tags")? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(map.len());
    for (key, value) in &map {
        let text = match value {
            Value::String(s) if s.trim_start().starts_with("$.") => {
                let path = s.trim();
                scalar_text(&path_get(msg, path)).ok_or_else(|| {
                    FlowError::Config(format!("标签 {key} 的路径 {path} 取不到标量值"))
                })?
            }
            other => scalar_text(other)
                .ok_or_else(|| FlowError::Config(format!("标签 {key} 的值必须是标量")))?,
        };
        out.push((key.clone(), text));
    }
    Ok(out)
}

/// 时间戳解析：数字按 epoch（< 1e11 视为秒）、字符串认纯数字 / RFC3339 / 常见日期时间格式。
#[cfg(feature = "datasource-sql")]
pub(crate) fn parse_ts_ms(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => {
            if let Some(raw) = n.as_i64() {
                Some(if raw.abs() >= 100_000_000_000 {
                    raw
                } else {
                    raw.saturating_mul(1000)
                })
            } else {
                n.as_f64().map(|f| (f * 1000.0) as i64)
            }
        }
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() {
                return None;
            }
            if let Ok(raw) = s.parse::<i64>() {
                return Some(if raw.abs() >= 100_000_000_000 {
                    raw
                } else {
                    raw.saturating_mul(1000)
                });
            }
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                return Some(dt.timestamp_millis());
            }
            for fmt in ["%Y-%m-%d %H:%M:%S%.3f", "%Y-%m-%d %H:%M:%S", "%Y/%m/%d %H:%M:%S"] {
                if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
                    return naive
                        .and_local_timezone(chrono::Local)
                        .single()
                        .map(|dt| dt.timestamp_millis());
                }
            }
            None
        }
        _ => None,
    }
}

/// 时间戳来源：`now` / `fixed` / `msg`（缺省）。None = 交给服务端落库时间。
#[cfg(feature = "datasource-sql")]
fn ts_ms_of(node: &RuntimeNode, msg: &Value) -> FlowResult<Option<i64>> {
    let mode = node
        .config
        .get("tsMode")
        .and_then(Value::as_str)
        .unwrap_or("msg")
        .trim()
        .to_ascii_lowercase();
    match mode.as_str() {
        "now" => Ok(Some(chrono::Local::now().timestamp_millis())),
        "fixed" => {
            let raw = node
                .config
                .get("tsValue")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if raw.is_empty() {
                return Ok(Some(chrono::Local::now().timestamp_millis()));
            }
            parse_ts_ms(&Value::String(raw.clone()))
                .map(Some)
                .ok_or_else(|| FlowError::Config(format!("tsValue 无法解析为时间戳：{raw}")))
        }
        _ => {
            if let Some(column) = node
                .config
                .get("tsColumn")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Some(ms) = parse_ts_ms(&path_get(msg, column)) {
                    return Ok(Some(ms));
                }
            }
            for key in ["ts", "timestamp", "time", "createdAt"] {
                if let Some(ms) = parse_ts_ms(&path_get(msg, key)) {
                    return Ok(Some(ms));
                }
            }
            Ok(None)
        }
    }
}

/// 消息里的数据行：`payload` 是对象 → 1 行；是对象数组 → 每元素 1 行。
#[cfg(feature = "datasource-sql")]
fn rows_of(msg: &Value) -> FlowResult<Vec<Value>> {
    let base = msg.get("payload").unwrap_or(msg);
    match base {
        Value::Array(items) => Ok(items.clone()),
        Value::Object(_) => Ok(vec![base.clone()]),
        Value::Null => Err(FlowError::Config(
            "消息 payload 为空，没有可写的时序数据".into(),
        )),
        other => Err(FlowError::Config(format!(
            "消息 payload 不是对象或对象数组：{other}"
        ))),
    }
}

/// 测点名的求值：模板对**当前上下文**展开；空则落通用测点（不静默改名，也不允许空名）。
#[cfg(feature = "datasource-sql")]
fn measurement_of_ctx(node: &RuntimeNode, ctx: &Value) -> String {
    let template = node
        .config
        .get("measurement")
        .and_then(Value::as_str)
        .unwrap_or("");
    let expanded = expand_template(template, ctx);
    if expanded.trim().is_empty() {
        DEFAULT_MEASUREMENT.to_string()
    } else {
        expanded.trim().to_string()
    }
}

/// 行上下文：把消息的 `payload` 换成当前行，其余顶层键（`ts`/`topic` 等）保留。
/// 这样 `meter_${payload.device}` 与 `meter_${device}` 在对象数组里都能逐行取到值。
#[cfg(feature = "datasource-sql")]
fn row_context(msg: &Value, row: &Value) -> Value {
    match msg {
        Value::Object(map) => {
            let mut ctx = map.clone();
            ctx.insert("payload".to_string(), row.clone());
            Value::Object(ctx)
        }
        _ => serde_json::json!({ "payload": row.clone() }),
    }
}

/// 一条消息 → 一到多个测点。
#[cfg(feature = "datasource-sql")]
fn points_of(node: &RuntimeNode, msg: &Value) -> FlowResult<Vec<LinePoint>> {
    let msg_ts = ts_ms_of(node, msg)?;
    let fields_cfg = json_object(node, "fields")?;

    let mut points: Vec<LinePoint> = Vec::new();
    match fields_cfg {
        // 显式字段表：整条消息（或整个 payload 对象）算一个点。
        Some(map) if !map.is_empty() => {
            let mut point = LinePoint::new(measurement_of_ctx(node, msg));
            for (key, value) in tags_of(node, msg)? {
                point = point.tag(key, value);
            }
            for (key, expr) in &map {
                point = point.field(key.clone(), field_value(expr, msg)?);
            }
            if let Some(ms) = msg_ts {
                point = point.at(ms);
            }
            points.push(point);
        }
        // 无字段表：从 payload 推导（对象 1 点 / 对象数组每元素 1 点）。
        // 测点名与标签都按**行上下文**展开——一行一个设备时，行内字段才是真正的设备名。
        _ => {
            for row in rows_of(msg)? {
                let Some(obj) = row.as_object() else {
                    return Err(FlowError::Config(
                        "从 payload 推导时序点时，每条数据必须是对象".into(),
                    ));
                };
                if obj.is_empty() {
                    return Err(FlowError::Config("payload 里没有可写字段".into()));
                }
                let ctx = row_context(msg, &row);
                let mut point = LinePoint::new(measurement_of_ctx(node, &ctx));
                for (key, value) in tags_of(node, &ctx)? {
                    point = point.tag(key, value);
                }
                for (key, value) in obj {
                    // 行内 `ts` 若存在，由下面的时间戳逻辑统一取，不写进字段列。
                    if key == "ts" || key == "timestamp" {
                        continue;
                    }
                    if let Some(field) = to_field(value) {
                        point = point.field(key.clone(), field);
                    }
                }
                if point.fields.is_empty() {
                    return Err(FlowError::Config(
                        "payload 里没有可写的标量字段（对象/数组不能作为时序字段）".into(),
                    ));
                }
                // 行内时间戳优先，其次消息时间，都没有就交给服务端。
                let row_ts = parse_ts_ms(&Value::String(
                    obj.get("ts")
                        .or_else(|| obj.get("timestamp"))
                        .and_then(scalar_text)
                        .unwrap_or_default(),
                ));
                if let Some(ms) = row_ts.or(msg_ts) {
                    point = point.at(ms);
                }
                points.push(point);
            }
        }
    }
    Ok(points)
}

/// 协议与库型的相容性：配错在写入前就报，不让现场等到「写失败」再猜。
#[cfg(feature = "datasource-sql")]
fn check_protocol(cfg: &db_driver::DatabaseConnectionConfig, protocol: &str) -> FlowResult<()> {
    let is_tsdb = matches!(
        cfg.db_type,
        DatabaseType::InfluxDB | DatabaseType::GreptimeDB | DatabaseType::ClickHouse
    );
    if !is_tsdb {
        return Err(FlowError::Config(format!(
            "{} 不是时序库：关系库/缓存/对象存储请分别用 idaq-db-write / idaq-redis-cmd / idaq-s3-put",
            cfg.describe()
        )));
    }
    match protocol {
        "line" if cfg.db_type == DatabaseType::ClickHouse => Err(FlowError::Config(
            "ClickHouse 不支持行协议写入：请把 protocol 设为 sql".into(),
        )),
        "sql" if cfg.db_type != DatabaseType::ClickHouse => Err(FlowError::Config(
            "InfluxDB / GreptimeDB 按行协议写入：请把 protocol 设为 line".into(),
        )),
        "line" | "sql" => Ok(()),
        other => Err(FlowError::Config(format!(
            "未知写入协议 {other}（可用 line / sql）"
        ))),
    }
}

impl TsdbWriteExec {
    fn protocol_of(node: &RuntimeNode) -> String {
        node.config
            .get("protocol")
            .and_then(Value::as_str)
            .unwrap_or("line")
            .trim()
            .to_ascii_lowercase()
    }

    fn on_error_of(node: &RuntimeNode) -> String {
        node.config
            .get("onError")
            .and_then(Value::as_str)
            .unwrap_or("raise")
            .trim()
            .to_ascii_lowercase()
    }

    #[cfg(feature = "datasource-sql")]
    fn precision_of(node: &RuntimeNode) -> Precision {
        Precision::from_lossy(
            node.config
                .get("precision")
                .and_then(Value::as_str)
                .unwrap_or("ms"),
        )
    }

    /// 消息级测点名：与 `points_of` 共用同一个求值函数，避免两处语义漂移。
    #[cfg(feature = "datasource-sql")]
    fn measurement_of(node: &RuntimeNode, msg: &Value) -> String {
        measurement_of_ctx(node, msg)
    }
}

#[async_trait]
impl NodeExecutor for TsdbWriteExec {
    fn handles(&self) -> &'static str {
        "idaq-tsdb-write"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    /// 同步入口不做 IO：引擎分发一律走异步入口，这里显式报错避免被误当恒等节点。
    fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
        Err(FlowError::Config(
            "时序库写入为异步执行体，只能经异步入口调用".into(),
        ))
    }

    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        #[cfg(feature = "datasource-sql")]
        {
            let protocol = Self::protocol_of(node);
            let precision = Self::precision_of(node);
            let on_error = Self::on_error_of(node);
            let cfg = db_config(node)?;
            check_protocol(&cfg, &protocol)?;
            let points = points_of(node, &payload)?;
            let measurement = Self::measurement_of(node, &payload);
            let timeout = timeout_of(node);
            let policy = RetryPolicy::of(&cfg);
            let started = std::time::Instant::now();
            let outcome = match with_retry(policy, || {
                db_driver::tsdb::write_points(
                    &cfg,
                    &points,
                    precision,
                    &measurement,
                    Some(timeout),
                )
            })
            .await
            {
                Ok(outcome) => outcome,
                Err(failure) => {
                    let message = fail_after_retry(failure).to_string();
                    if on_error == "drop" {
                        tracing::warn!(node = %node.id, error = %message, "flow tsdb write dropped");
                        return Ok(TransformOut::Drop(message));
                    }
                    return Err(FlowError::Config(message));
                }
            };
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let mut out = match payload {
                Value::Object(map) => map,
                _ => Map::new(),
            };
            out.insert(
                "payload".into(),
                serde_json::json!({
                    "measurement": measurement,
                    "points": outcome.points as u64,
                    "precision": precision.as_str(),
                }),
            );
            out.insert("engine".into(), Value::String(outcome.engine.clone()));
            out.insert("points".into(), Value::from(outcome.points as u64));
            out.insert("elapsedMs".into(), Value::from(elapsed_ms));
            out.insert("written".into(), Value::Bool(true));
            Ok(TransformOut::Value(Value::Object(out)))
        }
        #[cfg(not(feature = "datasource-sql"))]
        {
            let _ = (node, payload);
            Err(FlowError::Config(
                "当前构建未启用时序库写入执行体（datasource-sql）".into(),
            ))
        }
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let points = value.get("points").and_then(Value::as_u64).unwrap_or(0);
        let elapsed = value.get("elapsedMs").and_then(Value::as_u64).unwrap_or(0);
        let engine = value
            .get("engine")
            .and_then(Value::as_str)
            .unwrap_or("tsdb");
        Some(format!("写入成功 {points} 点（{engine}）· {elapsed}ms"))
    }
}

#[cfg(all(test, feature = "datasource-sql"))]
mod tests {
    use super::*;
    use crate::graph::NodeKind;
    use serde_json::json;
    use std::collections::HashMap;

    fn runtime_node(config: Value, db_type: &str, host: &str, port: u64, database: &str) -> RuntimeNode {
        let config = match config {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        RuntimeNode {
            id: "ts1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::from_iter([(
                "cfg-1".to_string(),
                Map::from_iter([
                    ("id".to_string(), json!("cfg-1")),
                    ("type".to_string(), json!("idaq-db-config")),
                    ("dbType".to_string(), json!(db_type)),
                    ("host".to_string(), json!(host)),
                    ("port".to_string(), json!(port)),
                    ("database".to_string(), json!(database)),
                ]),
            )]),
        }
    }

    #[test]
    fn template_expands_paths_and_keeps_literals() {
        let msg = json!({"payload": {"device": "D1"}, "topic": "t"});
        assert_eq!(
            expand_template("meter_${payload.device}", &msg),
            "meter_D1"
        );
        assert_eq!(expand_template("meter", &msg), "meter");
        // 取不到路径 → 空串，但两侧文本保留
        assert_eq!(expand_template("a${payload.nope}b", &msg), "ab");
        // 未闭合模板不吞字符
        assert_eq!(expand_template("a${payload.device", &msg), "a${payload.device");
    }

    #[test]
    fn ts_parsing_covers_epoch_rfc3339_and_plain_datetime() {
        assert_eq!(parse_ts_ms(&json!(1_700_000_000)), Some(1_700_000_000_000));
        assert_eq!(
            parse_ts_ms(&json!(1_700_000_000_123i64)),
            Some(1_700_000_000_123)
        );
        assert_eq!(
            parse_ts_ms(&json!("2026-12-14T12:00:01Z")),
            Some(1_797_249_601_000)
        );
        assert!(parse_ts_ms(&json!("2026-12-14 12:00:01")).is_some());
        assert_eq!(parse_ts_ms(&json!("不是时间")), None);
        assert_eq!(parse_ts_ms(&Value::Null), None);
    }

    #[test]
    fn ts_mode_msg_reads_configured_column_then_common_keys() {
        let node = runtime_node(
            json!({"tsMode": "msg", "tsColumn": "eventTime"}),
            "influxdb",
            "127.0.0.1",
            8086,
            "test",
        );
        let msg = json!({"eventTime": 1_700_000_000, "ts": 1_600_000_000});
        assert_eq!(
            ts_ms_of(&node, &msg).unwrap(),
            Some(1_700_000_000_000),
            "tsColumn 指定的字段优先于缺省 ts"
        );

        let node = runtime_node(json!({"tsMode": "msg"}), "influxdb", "127.0.0.1", 8086, "test");
        assert_eq!(ts_ms_of(&node, &json!({"ts": 1_700_000_000})).unwrap(), Some(1_700_000_000_000));
        // 消息里没有时间 → 交给服务端，绝不自己编一个
        assert_eq!(ts_ms_of(&node, &json!({"payload": 1})).unwrap(), None);
    }

    #[test]
    fn ts_mode_fixed_rejects_unparsable_value() {
        let node = runtime_node(
            json!({"tsMode": "fixed", "tsValue": "不是时间"}),
            "influxdb",
            "127.0.0.1",
            8086,
            "test",
        );
        let err = ts_ms_of(&node, &json!({})).expect_err("非法固定时间必须报错");
        assert!(err.to_string().contains("tsValue"));
    }

    #[test]
    fn points_are_derived_from_object_and_array_payloads() {
        let node = runtime_node(
            json!({"measurement": "meter_${payload.device}", "tags": {"site": "A1"}}),
            "influxdb",
            "127.0.0.1",
            8086,
            "test",
        );
        // 数组 payload：每元素一个点，标签与测点模板共用消息上下文
        let msg = json!({"payload": [{"device": "D1", "v": 1}, {"device": "D2", "v": 2.5}]});
        let points = points_of(&node, &msg).unwrap();
        assert_eq!(points.len(), 2, "对象数组应逐元素成点");
        assert_eq!(points[0].measurement, "meter_D1");
        assert_eq!(points[1].measurement, "meter_D2");
        assert_eq!(points[0].tags, vec![("site".to_string(), "A1".to_string())]);
        // 字段顺序是 BTree 序（device < v），按名取，不按下标
        let field = |p: &LinePoint, key: &str| {
            p.fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("缺字段 {key}"))
        };
        assert!(matches!(field(&points[0], "v"), FieldValue::Int(1)));
        assert!(matches!(field(&points[1], "v"), FieldValue::Float(v) if v == 2.5));
        assert!(matches!(field(&points[0], "device"), FieldValue::Str(s) if s == "D1"));

        // 对象 payload：一个点
        let msg = json!({"payload": {"device": "D9", "v": 3}});
        let points = points_of(&node, &msg).unwrap();
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].measurement, "meter_D9");
    }

    #[test]
    fn explicit_fields_win_over_payload_derivation() {
        let node = runtime_node(
            json!({
                "measurement": "meter",
                "fields": {"temp": "$.payload.t", "label": "static"},
                "tsMode": "msg"
            }),
            "influxdb",
            "127.0.0.1",
            8086,
            "test",
        );
        let msg = json!({"payload": {"t": 21.25, "ignored": 9}, "ts": 1_700_000_000});
        let points = points_of(&node, &msg).unwrap();
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].fields.len(), 2, "只有配置的字段，payload 其余键不入库");
        assert_eq!(points[0].timestamp, Some(1_700_000_000_000));
    }

    #[test]
    fn missing_field_path_is_a_config_error_not_a_silent_null() {
        let node = runtime_node(
            json!({"fields": {"temp": "$.payload.nope"}}),
            "influxdb",
            "127.0.0.1",
            8086,
            "test",
        );
        let err = points_of(&node, &json!({"payload": {"t": 1}}))
            .expect_err("取不到的字段表达式必须报错");
        assert!(err.to_string().contains("payload.nope"));
    }

    #[test]
    fn protocol_must_match_engine() {
        let influx = db_config(&runtime_node(
            json!({}),
            "influxdb",
            "127.0.0.1",
            8086,
            "test",
        ))
        .unwrap();
        check_protocol(&influx, "line").expect("行协议写给 InfluxDB 合法");
        let err = check_protocol(&influx, "sql").expect_err("InfluxDB 不接受 SQL 写入");
        assert!(err.to_string().contains("line"));

        let ch = db_config(&runtime_node(
            json!({}),
            "clickhouse",
            "127.0.0.1",
            8123,
            "default",
        ))
        .unwrap();
        check_protocol(&ch, "sql").expect("ClickHouse 只走 SQL 插入");
        assert!(check_protocol(&ch, "line").is_err());

        let sqlite = db_config(&runtime_node(
            json!({}),
            "sqlite",
            "127.0.0.1",
            0,
            "/tmp/x.db",
        ))
        .unwrap();
        let err = check_protocol(&sqlite, "line").expect_err("非时序库必须报错");
        assert!(err.to_string().contains("时序库"));
    }

    /// 真实 HTTP 往返：起一个最小 InfluxDB 桩，收回请求体按行协议核对。
    #[tokio::test]
    async fn line_protocol_is_posted_to_influx_over_real_http() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let captured = std::sync::Arc::new(tokio::sync::Mutex::new(String::new()));

        let sink = captured.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                let n = socket.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(split) = text.find("\r\n\r\n") {
                    let head = &text[..split];
                    let len = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if buf.len() >= split + 4 + len {
                        let body = String::from_utf8_lossy(&buf[split + 4..]).to_string();
                        *sink.lock().await = format!("{head}\n---\n{body}");
                        break;
                    }
                }
            }
            socket
                .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });

        let node = runtime_node(
            json!({
                "protocol": "line",
                "measurement": "meter_${payload.device}",
                "tags": {"site": "$.payload.site"},
                "fields": {"temp": "$.payload.temp"},
                "tsMode": "msg",
                "precision": "ms"
            }),
            "influxdb",
            "127.0.0.1",
            u64::from(port),
            "plant",
        );
        let msg = json!({
            "payload": {"device": "D1", "site": "line-A", "temp": 21.5},
            "ts": 1_700_000_000
        });
        let out = TsdbWriteExec.transform_async(&node, msg).await.expect("写入应成功");
        server.await.unwrap();

        let raw = captured.lock().await.clone();
        let text = raw.as_str();
        assert!(text.starts_with("POST /write?db=plant&precision=ms"), "写入口径: {text}");
        assert!(
            text.contains("meter_D1,site=line-A temp=21.5 1700000000000"),
            "请求体应为行协议测点: {text}"
        );

        let TransformOut::Value(value) = out else {
            panic!("时序写入应产出 Value");
        };
        assert_eq!(value.get("engine"), Some(&json!("influxdb")));
        assert_eq!(value.get("points"), Some(&json!(1)));
        assert_eq!(value.get("written"), Some(&json!(true)));
        let status = TsdbWriteExec
            .success_status(&node, &TransformOut::Value(value))
            .expect("应自述状态文案");
        assert!(status.contains("写入成功 1 点"), "状态文案: {status}");
    }

    #[tokio::test]
    async fn wrong_protocol_is_rejected_before_any_http() {
        let node = runtime_node(
            json!({"protocol": "sql", "fields": {"v": "$.payload.v"}}),
            "influxdb",
            "127.0.0.1",
            1,
            "plant",
        );
        let err = TsdbWriteExec
            .transform_async(&node, json!({"payload": {"v": 1}}))
            .await
            .expect_err("协议错配必须报错");
        assert!(err.to_string().contains("行协议"), "错误应指明正确协议: {err}");
    }
}