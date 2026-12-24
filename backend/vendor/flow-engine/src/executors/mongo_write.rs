//! 文档库写入执行体（`idaq-mongo-write`，能力编号 55）。
//!
//! 一条消息进来 → 折成一到多篇文档 → 按 `op` 写入集合 → 出结果消息。消息形状：
//!
//! ```text
//! { payload（原样保留）, engine:"mongodb", collection, op,
//!   inserted, updated, matched, upserted, elapsedMs }
//! ```
//!
//! 配置项：
//! - `collection`：集合名，支持 `${payload.device}` 模板（按设备分集合是常见做法）；
//! - `op`：`insertOne`（缺省）/ `insertMany` / `updateOne` / `updateMany` / `replaceOne`；
//! - `docTemplate`：要写的文档（JSON 对象），留空则从 `payload` 推导（对象 → 1 篇，
//!   对象数组 → 每元素 1 篇）；
//! - `filterPath`：**更新/替换类必填**（除非文档自带 `_id`），指向消息里做过滤条件的路径。
//!   驱动层拒绝「没有过滤条件就去更新」——绝不静默全表更新；
//! - `upsert`：过滤条件没命中时是否插入（更新类有效）。
//!
//! 更新类的语义：`docTemplate`（或推导出的文档）当「要写入的字段」，`filterPath` 取到的
//! 对象当「命中哪些行」。驱动层把字段包成 `$set` 并剔除 `_id`（Mongo 不允许改主键）。

use async_trait::async_trait;
use serde_json::Value;

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

#[cfg(feature = "datasource-doc")]
use serde_json::{json, Map};

#[cfg(feature = "datasource-doc")]
use super::db_common::{
    db_config, expand_template, fail_after_retry, path_get, timeout_of, with_retry, RetryPolicy,
};

pub struct MongoWriteExec;

// ---------------------------------------------------------------- 纯函数（可单测）

/// 配置里的 JSON 对象/数组（面板可能存对象，也可能存 JSON 字符串）。
#[cfg(feature = "datasource-doc")]
pub(crate) fn json_value_of(raw: Option<&Value>, what: &str) -> FlowResult<Option<Value>> {
    match raw {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => serde_json::from_str::<Value>(s.trim())
            .map(Some)
            .map_err(|e| FlowError::Config(format!("{what} 不是合法 JSON：{e}"))),
        Some(Value::Array(items)) if items.is_empty() => Ok(None),
        Some(Value::Object(map)) if map.is_empty() => Ok(None),
        Some(other) => Ok(Some(other.clone())),
    }
}

/// 待写文档：`docTemplate` 优先；留空则从 `payload` 推导。
#[cfg(feature = "datasource-doc")]
pub(crate) fn documents_of(node: &RuntimeNode, msg: &Value) -> FlowResult<Vec<Value>> {
    if let Some(value) = json_value_of(node.config.get("docTemplate"), "docTemplate")? {
        return match value {
            Value::Array(items) => Ok(items),
            Value::Object(_) => Ok(vec![value]),
            other => Err(FlowError::Config(format!(
                "docTemplate 必须是对象或对象数组，实际是：{other}"
            ))),
        };
    }

    let base = path_get(msg, "payload");
    match base {
        Value::Array(items) => {
            if items.is_empty() {
                return Err(FlowError::Config("payload 是空数组，没有可写的文档".into()));
            }
            Ok(items)
        }
        Value::Object(_) => Ok(vec![base]),
        Value::Null => Err(FlowError::Config(
            "消息 payload 为空，没有可写的文档".into(),
        )),
        other => Err(FlowError::Config(format!(
            "payload 不是对象或对象数组：{other}"
        ))),
    }
}

/// 过滤条件：`filterPath` 指向的路径取真值；取不到（Null）视为「没给条件」。
#[cfg(feature = "datasource-doc")]
pub(crate) fn filter_of(node: &RuntimeNode, msg: &Value) -> Option<Value> {
    let path = node
        .config
        .get("filterPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    match path_get(msg, path) {
        Value::Null => None,
        value => Some(value),
    }
}

// ---------------------------------------------------------------- 执行体

#[async_trait]
impl NodeExecutor for MongoWriteExec {
    fn handles(&self) -> &'static str {
        "idaq-mongo-write"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
        Err(FlowError::Config(
            "文档库写入为异步执行体，只能经异步入口调用".into(),
        ))
    }

    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        #[cfg(feature = "datasource-doc")]
        {
            let op_name = node
                .config
                .get("op")
                .and_then(Value::as_str)
                .unwrap_or("insertOne")
                .trim()
                .to_string();
            let op = db_driver::MongoWriteOp::from_lossy(&op_name);
            let collection = {
                let template = node
                    .config
                    .get("collection")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                expand_template(template, &payload).trim().to_string()
            };
            if collection.is_empty() {
                return Err(FlowError::Config(
                    "文档库写入缺少集合名：请填 collection（支持 ${payload.xxx} 模板）".into(),
                ));
            }
            let docs = documents_of(node, &payload)?;
            let filter = filter_of(node, &payload);
            // 更新/替换类不给条件就拿文档自带的 _id 兜（驱动层也会这么做，这里提前给出
            // 更清楚的报错位置——否则现场只看到「配置错误」而不知道是 filterPath 漏填）。
            if matches!(
                op,
                db_driver::MongoWriteOp::UpdateOne
                    | db_driver::MongoWriteOp::UpdateMany
                    | db_driver::MongoWriteOp::ReplaceOne
            ) && filter.is_none()
                && docs.first().and_then(|d| d.get("_id")).is_none()
            {
                return Err(FlowError::Config(format!(
                    "{op_name} 必须在 filterPath 里指明过滤条件（或让文档自带 _id），否则会变成全表更新"
                )));
            }
            let upsert = node
                .config
                .get("upsert")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let cfg = db_config(node)?;
            let timeout = timeout_of(node);
            let policy = RetryPolicy::of(&cfg);
            let on_error = node
                .config
                .get("onError")
                .and_then(Value::as_str)
                .unwrap_or("raise")
                .trim()
                .to_ascii_lowercase();

            let started = std::time::Instant::now();
            let receipt = match with_retry(policy, || {
                db_driver::mongo_write_documents(
                    &cfg,
                    &collection,
                    op,
                    docs.clone(),
                    filter.clone(),
                    upsert,
                    timeout,
                )
            })
            .await
            {
                Ok(receipt) => receipt,
                Err(failure) => {
                    let message = fail_after_retry(failure).to_string();
                    if on_error == "drop" {
                        tracing::warn!(node = %node.id, error = %message, "flow mongo write dropped");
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
            out.insert("engine".into(), json!("mongodb"));
            out.insert("collection".into(), json!(collection));
            out.insert("op".into(), json!(op.as_str()));
            out.insert("inserted".into(), json!(receipt.inserted));
            // `updated` 面向现场直觉：改了几行（不含 upsert 新插入的）。
            out.insert("updated".into(), json!(receipt.modified));
            out.insert("matched".into(), json!(receipt.matched));
            out.insert("upserted".into(), json!(receipt.upserted));
            out.insert("elapsedMs".into(), json!(elapsed_ms));
            Ok(TransformOut::Value(Value::Object(out)))
        }
        #[cfg(not(feature = "datasource-doc"))]
        {
            let _ = (node, payload);
            Err(FlowError::Config(
                "当前构建未启用文档库写入执行体（datasource-doc）".into(),
            ))
        }
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let collection = value
            .get("collection")
            .and_then(Value::as_str)
            .unwrap_or("?");
        let inserted = value.get("inserted").and_then(Value::as_u64).unwrap_or(0);
        let updated = value.get("updated").and_then(Value::as_u64).unwrap_or(0);
        let upserted = value.get("upserted").and_then(Value::as_u64).unwrap_or(0);
        let matched = value.get("matched").and_then(Value::as_u64).unwrap_or(0);
        let elapsed = value.get("elapsedMs").and_then(Value::as_u64).unwrap_or(0);
        Some(format!(
            "写入 {collection}：新增 {inserted} / 更新 {updated} / 命中 {matched} / upsert {upserted} · {elapsed}ms"
        ))
    }
}

#[cfg(all(test, feature = "datasource-doc"))]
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
            id: "m1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::from_iter([(
                "cfg-1".to_string(),
                Map::from_iter([
                    ("dbType".to_string(), json!("mongodb")),
                    ("host".to_string(), json!("127.0.0.1")),
                    ("port".to_string(), json!(27017)),
                    ("database".to_string(), json!("plant")),
                ]),
            )]),
        }
    }

    #[test]
    fn documents_fall_back_to_payload_object_and_array() {
        let n = node(json!({}));
        let docs = documents_of(&n, &json!({"payload": {"a": 1}})).unwrap();
        assert_eq!(docs, vec![json!({"a": 1})]);

        let docs = documents_of(&n, &json!({"payload": [{"a": 1}, {"a": 2}]})).unwrap();
        assert_eq!(docs.len(), 2, "对象数组应逐元素成文档");

        let err = documents_of(&n, &json!({"payload": []})).expect_err("空数组必须报错");
        assert!(err.to_string().contains("空数组"));
    }

    #[test]
    fn doc_template_wins_and_accepts_json_string_form() {
        let n = node(json!({"docTemplate": "{\"a\":1}"}));
        assert_eq!(
            documents_of(&n, &json!({"payload": {"b": 2}})).unwrap(),
            vec![json!({"a": 1})],
            "面板存字符串形态也要能解析"
        );

        let n = node(json!({"docTemplate": [{"a": 1}, {"a": 2}]}));
        assert_eq!(documents_of(&n, &json!({})).unwrap().len(), 2);

        let n = node(json!({"docTemplate": "不是JSON"}));
        let err = documents_of(&n, &json!({})).expect_err("非法 JSON 必须报错");
        assert!(err.to_string().contains("docTemplate"));
    }

    #[test]
    fn filter_path_yields_condition_or_none() {
        let n = node(json!({"filterPath": "payload.device"}));
        assert_eq!(
            filter_of(&n, &json!({"payload": {"device": "D1"}})),
            Some(json!("D1"))
        );
        assert_eq!(filter_of(&n, &json!({"payload": {}})), None, "取不到即视为没给条件");

        let n = node(json!({"filterPath": "  "}));
        assert_eq!(filter_of(&n, &json!({"payload": {"device": "D1"}})), None);
    }

    #[tokio::test]
    async fn update_without_filter_is_rejected_before_any_io() {
        let n = node(json!({
            "collection": "meters",
            "op": "updateMany",
            "docTemplate": {"v": 1}
        }));
        let err = MongoWriteExec
            .transform_async(&n, json!({"payload": {"v": 1}}))
            .await
            .expect_err("无过滤条件的更新必须报错");
        assert!(
            err.to_string().contains("全表更新"),
            "错误应说明后果: {err}"
        );
    }

    #[tokio::test]
    async fn missing_collection_is_a_config_error() {
        let n = node(json!({"collection": "${payload.none}", "op": "insertOne"}));
        let err = MongoWriteExec
            .transform_async(&n, json!({"payload": {"a": 1}}))
            .await
            .expect_err("集合名展开为空必须报错");
        assert!(err.to_string().contains("集合名"), "错误: {err}");
    }
}