//! 对象存储写入执行体（`idaq-s3-put`，能力编号 57）。
//!
//! 一条消息进来 → 序列化成对象体 → 按 SigV4 上传 → 出结果消息。消息形状：
//!
//! ```text
//! { payload（原样保留）, engine:"s3", bucket, key, url, etag, bytes, mode, elapsedMs }
//! ```
//!
//! 配置项：
//! - `bucket`：桶名（留空则用连接配置里的 `database`）；
//! - `prefix`：对象名前缀模板（如 `meter/${payload.site}`），空则不加前缀；
//! - `objectName`：对象名模板；留空则按 `时间戳.扩展名` 自动生成
//!   （扩展名由 `contentType` 推，查不到用 `.bin`）。**不静默用固定名覆盖同日数据**；
//! - `contentType`：缺省 `application/octet-stream`；
//! - `overwrite`：缺省 false——同 key 已存在时直接报「对象已存在」，避免把上一份数据冲掉。
//!
//! 对象体来源：
//! - `payload` 是字符串 → 原样按 UTF-8 字节写入（CSV/行协议/日志都走这条）；
//! - `payload` 是对象/数组 → 序列化成紧凑 JSON（`application/json` 场景）；
//! - 其余（数字/布尔/Null）→ 配置错误：对象存储不猜你想存什么。
//!
//! 大对象由驱动层自动走分片上传（>8MiB），节点不感知——同一条配置小文件大文件都能传。

use async_trait::async_trait;
use serde_json::Value;

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

#[cfg(feature = "datasource-s3")]
use serde_json::{json, Map};

#[cfg(feature = "datasource-s3")]
use super::db_common::{db_config, expand_template, timeout_of};

pub struct S3PutExec;

// ---------------------------------------------------------------- 纯函数（可单测）

/// `contentType` → 文件扩展名（自动命名用）。未知类型给 `bin`，不猜。
#[cfg(feature = "datasource-s3")]
pub(crate) fn ext_of(content_type: &str) -> &'static str {
    let base = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match base.as_str() {
        "application/json" => "json",
        "text/csv" => "csv",
        "text/plain" => "txt",
        "text/html" => "html",
        "application/xml" | "text/xml" => "xml",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/zip" => "zip",
        "application/octet-stream" => "bin",
        _ => "bin",
    }
}

/// 拼对象名：`prefix` + `objectName`，折叠重复斜杠、去掉首斜杠。
#[cfg(feature = "datasource-s3")]
pub(crate) fn join_key(prefix: &str, name: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for piece in [prefix, name] {
        for seg in piece.split('/') {
            let seg = seg.trim();
            if !seg.is_empty() {
                parts.push(seg);
            }
        }
    }
    parts.join("/")
}

/// 对象体：字符串按原文，对象/数组按紧凑 JSON。其余类型不猜。
#[cfg(feature = "datasource-s3")]
pub(crate) fn body_of(payload: &Value) -> FlowResult<Vec<u8>> {
    match payload {
        Value::String(s) => Ok(s.clone().into_bytes()),
        Value::Object(_) | Value::Array(_) => serde_json::to_vec(payload)
            .map_err(|e| FlowError::Config(format!("payload 序列化为 JSON 失败：{e}"))),
        Value::Null => Err(FlowError::Config(
            "消息 payload 为空，没有可上传的内容".into(),
        )),
        other => Err(FlowError::Config(format!(
            "payload 是标量（{other}），对象存储不知道要存什么：请让 payload 为字符串或对象"
        ))),
    }
}

/// 自动对象名：`<本地时间 YYYYMMDDHHMMSSmmm>.<ext>`。毫秒进名字，同秒多次写也不撞。
#[cfg(feature = "datasource-s3")]
pub(crate) fn auto_name(content_type: &str) -> String {
    let stamp = chrono::Local::now().format("%Y%m%d%H%M%S%3f").to_string();
    format!("{stamp}.{}", ext_of(content_type))
}

// ---------------------------------------------------------------- 执行体

#[async_trait]
impl NodeExecutor for S3PutExec {
    fn handles(&self) -> &'static str {
        "idaq-s3-put"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
        Err(FlowError::Config(
            "对象存储写入为异步执行体，只能经异步入口调用".into(),
        ))
    }

    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        #[cfg(feature = "datasource-s3")]
        {
            let content_type = node
                .config
                .get("contentType")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("application/octet-stream")
                .to_string();
            let body = body_of(&payload)?;

            let name = {
                let template = node
                    .config
                    .get("objectName")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let expanded = expand_template(template, &payload).trim().to_string();
                if expanded.is_empty() {
                    auto_name(&content_type)
                } else {
                    expanded
                }
            };
            let prefix = {
                let template = node
                    .config
                    .get("prefix")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                expand_template(template, &payload)
            };
            let key = join_key(&prefix, &name);
            if key.is_empty() {
                return Err(FlowError::Config("对象名为空：请检查 prefix/objectName 模板".into()));
            }

            let cfg = db_config(node)?;
            let bucket = node
                .config
                .get("bucket")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| cfg.database_or(""));
            if bucket.trim().is_empty() {
                return Err(FlowError::Config(
                    "对象存储缺少桶名：请在节点 bucket 或连接配置的 database 里填".into(),
                ));
            }
            let overwrite = node
                .config
                .get("overwrite")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let timeout = timeout_of(node);

            let started = std::time::Instant::now();
            let outcome = db_driver::put_object(
                &cfg,
                &bucket,
                &key,
                body.clone(),
                &content_type,
                overwrite,
                Some(timeout),
            )
            .await
            .map_err(|e| FlowError::Config(format!("对象上传失败：{}", e.message())))?;
            let elapsed_ms = started.elapsed().as_millis() as u64;

            let mut out = match payload {
                Value::Object(map) => map,
                _ => Map::new(),
            };
            out.insert("engine".into(), json!("s3"));
            out.insert("bucket".into(), json!(outcome.bucket));
            out.insert("key".into(), json!(outcome.key));
            out.insert("url".into(), json!(outcome.url));
            out.insert("etag".into(), json!(outcome.etag));
            out.insert("bytes".into(), json!(outcome.bytes as u64));
            out.insert("mode".into(), json!(outcome.mode));
            out.insert("elapsedMs".into(), json!(elapsed_ms));
            Ok(TransformOut::Value(Value::Object(out)))
        }
        #[cfg(not(feature = "datasource-s3"))]
        {
            let _ = (node, payload);
            Err(FlowError::Config(
                "当前构建未启用对象存储写入执行体（datasource-s3）".into(),
            ))
        }
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let bucket = value.get("bucket").and_then(Value::as_str).unwrap_or("?");
        let key = value.get("key").and_then(Value::as_str).unwrap_or("?");
        let bytes = value.get("bytes").and_then(Value::as_u64).unwrap_or(0);
        let mode = value.get("mode").and_then(Value::as_str).unwrap_or("single");
        let elapsed = value.get("elapsedMs").and_then(Value::as_u64).unwrap_or(0);
        Some(format!(
            "上传成功 {bucket}/{key} · {bytes}B（{mode}）· {elapsed}ms"
        ))
    }
}

#[cfg(all(test, feature = "datasource-s3"))]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_joins_without_double_slashes() {
        assert_eq!(join_key("meter/D1", "a.json"), "meter/D1/a.json");
        assert_eq!(join_key("/meter//D1/", "/a.json"), "meter/D1/a.json");
        assert_eq!(join_key("", "a.json"), "a.json");
        assert_eq!(join_key("meter", ""), "meter");
    }

    #[test]
    fn body_accepts_text_and_json_only() {
        assert_eq!(
            body_of(&json!("a,b\n1,2")).unwrap(),
            b"a,b\n1,2".to_vec()
        );
        assert_eq!(
            body_of(&json!({"a": 1})).unwrap(),
            br#"{"a":1}"#.to_vec(),
            "对象序列化成紧凑 JSON"
        );
        assert_eq!(body_of(&json!([1, 2])).unwrap(), b"[1,2]".to_vec());

        let err = body_of(&Value::Null).expect_err("空 payload 必须报错");
        assert!(err.to_string().contains("为空"));
        let err = body_of(&json!(42)).expect_err("标量必须报错而不是猜");
        assert!(err.to_string().contains("标量"));
    }

    #[test]
    fn extension_mapping_covers_common_types() {
        assert_eq!(ext_of("application/json; charset=utf-8"), "json");
        assert_eq!(ext_of("text/csv"), "csv");
        assert_eq!(ext_of("IMAGE/PNG"), "png");
        assert_eq!(ext_of("application/x-unknown"), "bin");
    }

    #[test]
    fn auto_name_has_extension_and_no_slashes() {
        let name = auto_name("text/csv");
        assert!(name.ends_with(".csv"), "自动名应带扩展名: {name}");
        assert!(!name.contains('/'), "自动名不能带路径分隔: {name}");
        assert!(name.len() >= 18, "自动名应带毫秒时间戳: {name}");
    }
}