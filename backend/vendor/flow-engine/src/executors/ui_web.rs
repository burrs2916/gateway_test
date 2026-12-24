//! 网页显示汇（`idaq-ui-web`，能力编号 63，显示族）。
//!
//! 入 1 出 0：一条消息进来 → 拼出**运行画面要加载的最终地址** → 不产生路由消息。
//! 与 62 同理，画面从引擎状态快照的 `NodeStatus.latest` 读产出；这里给出的 `url` 就是
//! iframe 的 `src`，状态文案回报最终地址（现场不打开画面也能确认参数拼对了）。
//!
//! 输出消息：
//!
//! ```text
//! {
//!   ui: { kind: "web" },
//!   url,            // 最终地址（已展开模板、已并入 params）
//!   params,         // 实际并入的查询参数（值已解码前形态，便于排查）
//!   refreshMs, width, height, title?, ts,
//!   payload: <进入时的消息原文>
//! }
//! ```
//!
//! 两处模板，语义分得清：
//! - `urlTemplate`：`${payload.device}` 等占位**原样替换**（路径段里不该被转义）；
//! - `params`：键值对，值支持同一套模板，替换后**按查询参数规则百分号编码**
//!   （中文、空格、`&`、`#` 都不会把地址拼坏）。
//!
//! 地址必须是绝对的 `http://` / `https://`——iframe 加载不了相对路径，与其在画面上白屏，
//! 不如在部署时就报配置错。`refreshMs` 为 0 表示不刷新；`width`/`height` 为 0 表示跟随容器。

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use super::db_common::{expand_template, scalar_text_of};
use crate::error::{FlowError, FlowResult};

/// 刷新周期上限（毫秒）：再密就是拿画面当轮询器，现场该改用推送。
pub const MAX_REFRESH_MS: u64 = 3_600_000;
/// 尺寸上限（像素）：超过就是 8K 屏，不该由节点兜底。
pub const MAX_DIMENSION: u64 = 16_384;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- 纯函数（可单测）

/// 查询参数百分号编码（RFC 3986 unreserved 之外的字节一律 `%XX`）。
/// 自己实现而不引 crate：只有一处用途，且必须与浏览器 `URLSearchParams` 的编码口径一致。
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 面板 `params`（对象或 JSON 字符串）→ `[(键, 值模板)]`。非对象形态返回空表。
pub fn config_params(node: &RuntimeNode) -> Vec<(String, String)> {
    let raw = match node.config.get("params") {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Vec::new();
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(value) => value,
                // 面板存了非 JSON 文本：不是键值对，按配置错处理更诚实，这里先返回空。
                Err(_) => return Vec::new(),
            }
        }
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(Value::Array(_)) | Some(_) | None => return Vec::new(),
    };
    match raw {
        Value::Object(map) => map
            .into_iter()
            .filter_map(|(key, value)| {
                scalar_text_of(&value).map(|text| (key, text))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 模板展开 + 编码后的查询串（不含 `?`）。
pub fn query_string(params: &[(String, String)], msg: &Value) -> String {
    params
        .iter()
        .map(|(key, tpl)| {
            let value = expand_template(tpl, msg);
            format!("{}={}", percent_encode(key), percent_encode(&value))
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// 把查询串并入地址：已有 `?` 用 `&` 续，片段（`#…`）永远留在最后。
pub fn merge_query(url: &str, query: &str) -> String {
    if query.is_empty() {
        return url.to_string();
    }
    match url.split_once('#') {
        Some((head, frag)) => {
            let sep = if head.contains('?') { '&' } else { '?' };
            format!("{head}{sep}{query}#{frag}")
        }
        None => {
            let sep = if url.contains('?') { '&' } else { '?' };
            format!("{url}{sep}{query}")
        }
    }
}

/// 校验并归一最终地址：只接受绝对 `http(s)://`。
pub fn validated_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    if url.is_empty() {
        return Err(
            "网页地址为空：请在 urlTemplate 填完整地址（支持 ${payload.xxx} 模板）".to_string(),
        );
    }
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(format!(
            "网页地址必须是绝对的 http:// 或 https:// 地址（当前：{url}）；iframe 无法加载相对路径"
        ));
    }
    if url.len() > 8_192 {
        return Err("网页地址过长（超过 8192 字符），请检查模板是否把整段数据拼进了地址".to_string());
    }
    Ok(url.to_string())
}

fn refresh_ms_of(node: &RuntimeNode) -> u64 {
    node.config
        .get("refreshMs")
        .and_then(Value::as_u64)
        .filter(|ms| *ms > 0)
        .map(|ms| ms.min(MAX_REFRESH_MS))
        .unwrap_or(0)
}

fn dimension_of(node: &RuntimeNode, key: &str) -> u64 {
    node.config
        .get(key)
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .map(|n| n.min(MAX_DIMENSION))
        .unwrap_or(0)
}

/// 组装画面网页补丁（纯函数）。
pub fn build_web_message(node: &RuntimeNode, msg: &Value) -> FlowResult<Value> {
    let template = node
        .config
        .get("urlTemplate")
        .or_else(|| node.config.get("url"))
        .and_then(Value::as_str)
        .unwrap_or("");
    // 模板展开在最前：地址本身就是模板，展开失败等于没配地址。
    let expanded = expand_template(template, msg);
    let params = config_params(node);
    let resolved: Vec<(String, String)> = params
        .iter()
        .map(|(key, tpl)| (key.clone(), expand_template(tpl, msg)))
        .collect();
    let query = query_string(&params, msg);
    let url = merge_query(&expanded, &query);
    let url = validated_url(&url).map_err(FlowError::Config)?;

    let mut out = Map::new();
    out.insert("ui".into(), json!({ "kind": "web" }));
    out.insert("url".into(), json!(url));
    out.insert(
        "params".into(),
        Value::Object(
            resolved
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect(),
        ),
    );
    out.insert("refreshMs".into(), json!(refresh_ms_of(node)));
    out.insert("width".into(), json!(dimension_of(node, "width")));
    out.insert("height".into(), json!(dimension_of(node, "height")));
    if let Some(title) = node
        .config
        .get("title")
        .and_then(Value::as_str)
        .map(|tpl| expand_template(tpl, msg).trim().to_string())
        .filter(|s| !s.is_empty())
    {
        out.insert("title".into(), json!(title));
    }
    out.insert("ts".into(), json!(now_ms()));
    out.insert("payload".into(), msg.clone());
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------- 执行体

pub struct UiWebExec;

#[async_trait]
impl NodeExecutor for UiWebExec {
    fn handles(&self) -> &'static str {
        "idaq-ui-web"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Display
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let message = build_web_message(node, &payload)?;
        let shown_url = message
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        tracing::debug!(node = %node.id, url = %shown_url, "flow web sink");
        Ok(TransformOut::Value(message))
    }

    /// 状态文案 = 最终地址（截断到 60 字符，画布角标放不下长 URL）。
    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let url = value.get("url").and_then(Value::as_str)?;
        let shown = if url.chars().count() > 60 {
            format!("{}…", url.chars().take(60).collect::<String>())
        } else {
            url.to_string()
        };
        Some(shown)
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
            id: "w1".into(),
            kind: NodeKind::Display,
            wires: Vec::new(),
            config,
            deps: HashMap::new(),
        }
    }

    #[test]
    fn template_placeholders_are_expanded_in_path_segments() {
        let out = build_web_message(
            &node(json!({"urlTemplate": "http://10.0.0.9:8080/graph/${payload.device}"})),
            &json!({"payload": {"device": "pump-1"}}),
        )
        .unwrap();
        assert_eq!(out["url"], "http://10.0.0.9:8080/graph/pump-1");
        assert_eq!(out["ui"]["kind"], "web");
    }

    #[test]
    fn params_are_encoded_and_appended() {
        let out = build_web_message(
            &node(json!({
                "urlTemplate": "http://bi.local/dashboard",
                "params": {"line": "${payload.line}", "name": "一号 泵&a=b"}
            })),
            &json!({"payload": {"line": "A/1"}}),
        )
        .unwrap();
        let url = out["url"].as_str().unwrap();
        assert!(url.starts_with("http://bi.local/dashboard?"), "缺问号接不住参数");
        assert!(url.contains("line=A%2F1"), "路径斜杠必须转义：{url}");
        assert!(
            url.contains("name=%E4%B8%80%E5%8F%B7%20%E6%B3%B5%26a%3Db"),
            "空格与 & 必须转义：{url}"
        );
        // 面板原值回报（未编码），排查时看得懂
        assert_eq!(out["params"]["name"], "一号 泵&a=b");
    }

    #[test]
    fn existing_query_and_fragment_are_preserved() {
        let out = build_web_message(
            &node(json!({
                "urlTemplate": "http://x.local/a?k=1#sec",
                "params": {"n": "2"}
            })),
            &json!({}),
        )
        .unwrap();
        assert_eq!(out["url"], "http://x.local/a?k=1&n=2#sec");
    }

    #[test]
    fn params_json_string_is_parsed() {
        let out = build_web_message(
            &node(json!({
                "urlTemplate": "http://x.local/a",
                "params": "{\"n\": \"${payload.n}\"}"
            })),
            &json!({"payload": {"n": 7}}),
        )
        .unwrap();
        assert_eq!(out["url"], "http://x.local/a?n=7");
    }

    #[test]
    fn non_absolute_url_is_a_config_error() {
        let err = build_web_message(&node(json!({"urlTemplate": "/local/page"})), &json!({}))
            .expect_err("相对路径必须报错");
        assert!(err.to_string().contains("http://"), "错误文案要指明怎么改");
    }

    #[test]
    fn empty_template_is_a_config_error() {
        let err = build_web_message(&node(json!({})), &json!({})).expect_err("空地址必须报错");
        assert!(err.to_string().contains("urlTemplate"));
    }

    #[test]
    fn refresh_and_dimensions_are_clamped() {
        let out = build_web_message(
            &node(json!({
                "urlTemplate": "http://x.local/",
                "refreshMs": 999_999_999,
                "width": 99_999,
                "height": 720
            })),
            &json!({}),
        )
        .unwrap();
        assert_eq!(out["refreshMs"], MAX_REFRESH_MS);
        assert_eq!(out["width"], MAX_DIMENSION);
        assert_eq!(out["height"], 720);
    }

    #[test]
    fn zero_refresh_means_no_refresh() {
        let out = build_web_message(
            &node(json!({"urlTemplate": "http://x.local/", "refreshMs": 0})),
            &json!({}),
        )
        .unwrap();
        assert_eq!(out["refreshMs"], 0);
    }

    #[test]
    fn status_reports_final_url_truncated() {
        let exec = UiWebExec;
        let long = format!(
            "http://x.local/{}",
            "a".repeat(200)
        );
        let out = TransformOut::Value(
            build_web_message(&node(json!({"urlTemplate": long})), &json!({})).unwrap(),
        );
        let text = exec.success_status(&node(json!({})), &out).unwrap();
        assert!(text.chars().count() <= 61, "状态文案要截断：{text}");
        assert!(text.ends_with('…'));
    }

    #[test]
    fn node_is_a_display_sink_with_no_output_port() {
        let exec = UiWebExec;
        assert_eq!(exec.handles(), "idaq-ui-web");
        assert_eq!(exec.kind(), NodeKind::Display);
        assert_eq!(exec.io_period_ms(&node(json!({}))), None);
    }
}