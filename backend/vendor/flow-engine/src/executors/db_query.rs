//! 数据库查询执行体（`idaq-db-query`，能力编号 51）。
//!
//! 一条消息进来 → 按配置的 SQL 与消息路径取参 → 走共享驱动层（参数绑定，不拼串）→
//! 出一条结果消息。消息形状：
//!
//! ```text
//! { payload: <rows|first|count>, engine, columns, rowCount, rowsAffected, elapsedMs }
//! ```
//!
//! 配置项：`db`（配置节点引用）、`sql`、`params`（消息路径数组）、`timeout`（毫秒）、
//! `maxRow`（0 = 不限）、`output`（`rows` / `first` / `count`）。
//!
//! 重试：连接类错误（连不上 / 超时 / 内部异常）按配置节点 `options` 的 `retryAttempts`
//! （缺省 3 次）与 `retryBaseMs`（缺省 250ms，指数增长、单次封顶 5s）退避重试；数据类错误
//! （语法、约束）立即失败。`timeout` 按**单次尝试**计，不退避时间。
//!
//! feature 分档：`datasource-sql` 关掉时执行体仍注册（否则节点会被判成 Unsupported），
//! 但执行一律返回显式错误——**绝不透传伪装成功**。

use async_trait::async_trait;
use serde_json::Value;

#[cfg(feature = "datasource-sql")]
use serde_json::Map;

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

#[cfg(feature = "datasource-sql")]
use super::db_common::{
    collect_params, db_config, fail_after_retry, timeout_of, with_retry, RetryPolicy,
};

pub struct DbQueryExec;

impl DbQueryExec {
    /// SQL 语句。空语句是配置问题，必须在执行前就报出来。
    fn sql_of(node: &RuntimeNode) -> FlowResult<String> {
        let sql = node
            .config
            .get("sql")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if sql.is_empty() {
            return Err(FlowError::Config(
                "查询节点缺少 SQL 语句（配置项 sql 为空）".into(),
            ));
        }
        Ok(sql)
    }

    /// 参数取值路径，按占位符顺序。缺省空数组 = 无参查询。
    fn param_paths(node: &RuntimeNode) -> Vec<String> {
        node.config
            .get("params")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 返回行数上限，0 或缺省 = 不限。
    fn max_row(node: &RuntimeNode) -> Option<usize> {
        node.config
            .get("maxRow")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            .map(|n| n as usize)
    }

    fn output_mode(node: &RuntimeNode) -> String {
        node.config
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or("rows")
            .to_string()
    }

    /// 把驱动结果按 output 形态折进 payload。
    #[cfg(feature = "datasource-sql")]
    fn shape(outcome: &db_driver::QueryOutcome, mode: &str, max_row: Option<usize>) -> Value {
        let mut rows = outcome.rows.clone();
        if let Some(limit) = max_row {
            rows.truncate(limit);
        }
        match mode {
            "first" => rows.into_iter().next().unwrap_or(Value::Null),
            // 读取取行数、写入影响取行数：两条路径都落在 count 语义上。
            "count" => Value::from(if outcome.columns.is_empty() {
                outcome.rows_affected
            } else {
                outcome.row_count() as u64
            }),
            _ => Value::Array(rows),
        }
    }

    /// 结果消息：以入站消息为底（保留 topic 等旁路字段），再覆盖结果字段。
    #[cfg(feature = "datasource-sql")]
    fn with_result(payload: Value, outcome: &db_driver::QueryOutcome, value: Value, elapsed_ms: u64) -> Value {
        let mut out = match payload {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        out.insert("payload".into(), value);
        out.insert("engine".into(), Value::String(outcome.engine.clone()));
        out.insert("columns".into(), serde_json::json!(outcome.columns));
        out.insert("rowCount".into(), Value::from(outcome.row_count() as u64));
        out.insert("rowsAffected".into(), Value::from(outcome.rows_affected));
        out.insert("elapsedMs".into(), Value::from(elapsed_ms));
        Value::Object(out)
    }
}

#[async_trait]
impl NodeExecutor for DbQueryExec {
    fn handles(&self) -> &'static str {
        "idaq-db-query"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    /// 同步入口不会做 IO：引擎分发一律走异步入口，这里显式报错避免被误当恒等节点。
    fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
        Err(FlowError::Config(
            "数据库查询为异步执行体，只能经异步入口调用".into(),
        ))
    }

    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        let sql = Self::sql_of(node)?;
        let mode = Self::output_mode(node);
        let max_row = Self::max_row(node);
        let paths = Self::param_paths(node);

        #[cfg(feature = "datasource-sql")]
        {
            let cfg = db_config(node)?;
            let policy = RetryPolicy::of(&cfg);
            let params = collect_params(&payload, &paths);
            let timeout = timeout_of(node);
            let started = std::time::Instant::now();
            // 连接类错误退避重试；数据类错误立即失败（见 RetryPolicy 说明）。
            let outcome = match with_retry(policy, || {
                db_driver::execute_sql_params_with_timeout(&cfg, &sql, &params, timeout)
            })
            .await
            {
                Ok(outcome) => outcome,
                Err(failure) => return Err(fail_after_retry(failure)),
            };
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let value = Self::shape(&outcome, &mode, max_row);
            Ok(TransformOut::Value(Self::with_result(payload, &outcome, value, elapsed_ms)))
        }
        #[cfg(not(feature = "datasource-sql"))]
        {
            // 保持变量被读到，避免未使用告警；同时如实说明构建档位缺什么。
            let _ = (&sql, &mode, &max_row, &paths, &payload);
            Err(FlowError::Config(
                "当前构建未启用数据库执行体（datasource-sql）".into(),
            ))
        }
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let rows = value.get("rowCount").and_then(Value::as_u64).unwrap_or(0);
        let elapsed = value.get("elapsedMs").and_then(Value::as_u64).unwrap_or(0);
        Some(format!("查询成功 {rows} 行 · {elapsed}ms"))
    }
}

#[cfg(all(test, feature = "datasource-sql"))]
mod tests {
    use super::*;
    use crate::graph::NodeKind;
    use serde_json::json;
    use std::collections::HashMap;

    fn runtime_node(config: Value, db_config_node: Option<Value>) -> RuntimeNode {
        let config = match config {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        let mut deps = HashMap::new();
        if let Some(Value::Object(cfg)) = db_config_node {
            deps.insert("cfg-1".to_string(), cfg);
        }
        RuntimeNode {
            id: "q1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps,
        }
    }

    fn boxed_db_config_node() -> Value {
        json!({
            "id": "cfg-1",
            "type": "idaq-db-config",
            "dbType": "sqlite",
            "database": "/tmp/idaq-craft-db-query-test.db"
        })
    }

    #[tokio::test]
    async fn empty_sql_is_rejected_before_touching_any_driver() {
        let node = runtime_node(json!({}), Some(boxed_db_config_node()));
        let err = DbQueryExec
            .transform_async(&node, json!({"payload": 1}))
            .await
            .expect_err("空 SQL 必须报错");
        assert!(err.to_string().contains("sql"), "错误要指明缺的是 SQL");
    }

    #[tokio::test]
    async fn missing_db_config_is_reported_as_config_error() {
        let node = runtime_node(json!({"sql": "SELECT 1 AS v"}), None);
        let err = DbQueryExec
            .transform_async(&node, json!({"payload": 1}))
            .await
            .expect_err("缺配置必须报错");
        assert!(err.to_string().contains("idaq-db-config"));
    }

    #[tokio::test]
    async fn rows_output_carries_columns_and_elapsed() {
        let path = "/tmp/idaq-craft-db-query-rows.db";
        let _ = std::fs::remove_file(path);
        let node = runtime_node(
            json!({"sql": "SELECT 1 AS a, 'x' AS b", "output": "rows"}),
            Some(json!({
                "id": "cfg-1",
                "type": "idaq-db-config",
                "dbType": "sqlite",
                "database": path
            })),
        );
        let out = DbQueryExec
            .transform_async(&node, json!({"payload": 0, "topic": "t1"}))
            .await
            .expect("查询应成功");
        let TransformOut::Value(value) = out else {
            panic!("查询应产出 Value");
        };
        assert_eq!(value.get("payload"), Some(&json!([{"a": 1, "b": "x"}])));
        assert_eq!(value.get("columns"), Some(&json!(["a", "b"])));
        assert_eq!(value.get("rowCount"), Some(&json!(1)));
        assert_eq!(value.get("topic"), Some(&json!("t1")), "入站旁路字段要保留");
        assert!(value.get("elapsedMs").and_then(Value::as_u64).is_some());
        let status = DbQueryExec.success_status(&node, &TransformOut::Value(value));
        let status = status.expect("查询执行体应自述状态文案");
        assert!(status.starts_with("查询成功 1 行"), "状态文案应含行数: {status}");
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn params_are_bound_from_message_paths() {
        let path = "/tmp/idaq-craft-db-query-params.db";
        let _ = std::fs::remove_file(path);
        let sql = "CREATE TABLE IF NOT EXISTS t (v INTEGER)";
        let node = runtime_node(
            json!({"sql": sql}),
            Some(json!({
                "id": "cfg-1",
                "type": "idaq-db-config",
                "dbType": "sqlite",
                "database": path
            })),
        );
        DbQueryExec
            .transform_async(&node, json!({"payload": null}))
            .await
            .expect("建表应成功");

        let node = runtime_node(
            json!({
                "sql": "SELECT ? AS v",
                "params": ["payload.v"],
                "output": "first"
            }),
            Some(json!({
                "id": "cfg-1",
                "type": "idaq-db-config",
                "dbType": "sqlite",
                "database": path
            })),
        );
        let out = DbQueryExec
            .transform_async(&node, json!({"payload": {"v": 7}}))
            .await
            .expect("带参查询应成功");
        let TransformOut::Value(value) = out else {
            panic!("查询应产出 Value");
        };
        assert_eq!(value.get("payload"), Some(&json!({"v": 7})));
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn count_output_reports_row_count() {
        let path = "/tmp/idaq-craft-db-query-count.db";
        let _ = std::fs::remove_file(path);
        let node = runtime_node(
            json!({
                "sql": "SELECT 1 AS v UNION ALL SELECT 2 UNION ALL SELECT 3",
                "output": "count",
                "maxRow": 1
            }),
            Some(json!({
                "id": "cfg-1",
                "type": "idaq-db-config",
                "dbType": "sqlite",
                "database": path
            })),
        );
        let out = DbQueryExec
            .transform_async(&node, json!({"payload": null}))
            .await
            .expect("计数查询应成功");
        let TransformOut::Value(value) = out else {
            panic!("查询应产出 Value");
        };
        assert_eq!(value.get("payload"), Some(&json!(3)), "count 取总行数，不受 maxRow 截断");
        let _ = std::fs::remove_file(path);
    }
}