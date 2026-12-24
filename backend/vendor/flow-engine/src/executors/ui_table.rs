//! 表格显示汇（`idaq-ui-table`，能力编号 62，显示族）。
//!
//! 入 1 出 0：一条消息进来 → 归一成**运行画面可直接渲染的表格补丁** → 不产生路由消息。
//! 画面从这里拿到数据只有一条路：引擎状态快照的 `NodeStatus.latest`（表 18「节点最新值」）。
//! 所以这个执行体的产出形状必须与前端 `TableModel` 同构，前端 `normalizeTablePayload`
//! 拿到就能用，不需要再猜字段名。
//!
//! 输出消息：
//!
//! ```text
//! {
//!   ui: { kind: "table" },
//!   title, pageSize, emptyText,
//!   columns: [{ field, header, type, align, width, format, unit?, sortable?, visible? }],
//!   data: [ { 字段: 值, ... } ],
//!   total, truncated, ts,
//!   payload: <进入时的消息原文>
//! }
//! ```
//!
//! 归一规则与前端 `normalizeTablePayload` 同口径（`src/editor/data/tableData/rows.ts`）：
//!
//! | 进入的 `dataPath` 值 | 处理 |
//! | --- | --- |
//! | JSON 字符串（`[`/`{` 开头） | 先解析再归类；解析失败按「非表数据」报错 |
//! | 对象数组 | 直接作行，按首条推断列类型 |
//! | 二维数组 | 按列序编号成 `字段1..n`，转对象行 |
//! | 标量数组 | 单列 `value`，一行一个值 |
//! | `{columns, data}` / `{columns, rows}` | 认列定义；`rows` 按列序转对象 |
//! | 单条记录对象 | 转「字段 / 值」两列（前端同款降级形态） |
//!
//! 列定义以面板 `columns` 为准（`key`/`label` 是面板写法，这里折成 `field`/`header`）；
//! 数据里有、面板没配的字段自动追加在末尾——不让任何一列数据在画面上消失。
//! `precision` 折成前端认得的 `format` 数字串（`formatCellDisplay` 按它 `toFixed`），
//! `unit` 原样带出（渲染层拼在数值后，`ColumnDef` 本身没有这个字段）。
//!
//! 出 0 端口意味着「零下游」是正常拓扑，引擎不再对汇节点告警；状态文案报行数列数，
//! 现场看画布就能知道表到底有没有进数据。

use std::collections::BTreeSet;

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use super::db_common::{expand_template, path_get, scalar_text_of};
use crate::error::{FlowError, FlowResult};

/// 行数上限（与前端 `MAX_TABLE_ROWS` 一致）：超出截断并在消息里标明 `truncated`。
pub const MAX_TABLE_ROWS: usize = 10_000;
/// 缺省分页大小（行/页）。
pub const DEFAULT_PAGE_SIZE: u64 = 20;
/// 缺省空态文案。
pub const DEFAULT_EMPTY_TEXT: &str = "—";

/// 列类型白名单（与前端 `ColumnDef.type` 一致）。不在表内的值一律退回 `text`。
const COLUMN_TYPES: &[&str] = &[
    "text", "number", "date", "boolean", "status", "link", "image", "select",
];

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- 纯函数（可单测）

/// 面板 `columns` 的写法归一成前端 `ColumnDef`：`key→field`、`label→header`、
/// `precision→format`，`unit` 原样带出。字符串项按 `field:header:type` 解析（前端同款）。
pub fn normalize_column(raw: &Value) -> Option<Value> {
    match raw {
        Value::String(text) => {
            let parts: Vec<&str> = text.split(':').map(str::trim).collect();
            let field = parts.first().copied().unwrap_or("");
            if field.is_empty() {
                return None;
            }
            let header = parts.get(1).filter(|s| !s.is_empty()).unwrap_or(&field);
            let mut out = Map::new();
            out.insert("field".into(), json!(field));
            out.insert("header".into(), json!(header));
            if let Some(ty) = parts.get(2).and_then(|t| column_type(t)) {
                out.insert("type".into(), json!(ty));
            }
            Some(Value::Object(out))
        }
        Value::Object(map) => {
            let field = map
                .get("field")
                .or_else(|| map.get("key"))
                .and_then(scalar_text_of)
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if field.is_empty() {
                return None;
            }
            let header = map
                .get("header")
                .or_else(|| map.get("label"))
                .and_then(scalar_text_of)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| field.clone());
            let mut out = Map::new();
            out.insert("field".into(), json!(field));
            out.insert("header".into(), json!(header));
            if let Some(ty) = map.get("type").and_then(scalar_text_of).and_then(|t| column_type(&t)) {
                out.insert("type".into(), json!(ty));
            }
            // precision → format：前端按 format 是纯数字串时 toFixed，正好是精度语义。
            if let Some(fmt) = map
                .get("format")
                .and_then(scalar_text_of)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    map.get("precision")
                        .and_then(|v| v.as_u64().map(|n| n.to_string()))
                        .or_else(|| {
                            map.get("precision")
                                .and_then(Value::as_str)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                        })
                })
            {
                out.insert("format".into(), json!(fmt));
            }
            if let Some(unit) = map
                .get("unit")
                .and_then(scalar_text_of)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                out.insert("unit".into(), json!(unit));
            }
            for key in ["width", "align"] {
                if let Some(text) = map
                    .get(key)
                    .and_then(scalar_text_of)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                {
                    // align 只认三值，其它取值丢掉（前端 renderer 会走缺省对齐）。
                    if key == "align" && !matches!(text.as_str(), "left" | "center" | "right") {
                        continue;
                    }
                    out.insert(key.into(), json!(text));
                }
            }
            for key in ["sortable", "visible"] {
                if let Some(flag) = map.get(key).and_then(Value::as_bool) {
                    out.insert(key.into(), json!(flag));
                }
            }
            Some(Value::Object(out))
        }
        _ => None,
    }
}

fn column_type(text: &str) -> Option<&'static str> {
    let lower = text.trim().to_ascii_lowercase();
    COLUMN_TYPES
        .iter()
        .find(|ty| **ty == lower.as_str())
        .copied()
}

/// 面板 `columns` 配置（数组或 JSON 字符串）→ 归一后的列定义列表。
pub fn config_columns(node: &RuntimeNode) -> Vec<Value> {
    let raw = match node.config.get("columns") {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Vec::new();
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(value) => value,
                // 面板存的是逗号分隔字段名：按前端 `parseColumnDefs` 的字符串分支处理。
                Err(_) => Value::Array(
                    trimmed
                        .split(',')
                        .map(|s| Value::String(s.trim().to_string()))
                        .collect(),
                ),
            }
        }
        Some(Value::Array(items)) => Value::Array(items.clone()),
        _ => return Vec::new(),
    };
    match raw {
        Value::Array(items) => items.iter().filter_map(normalize_column).collect(),
        _ => Vec::new(),
    }
}

/// 由样本值推断列类型（对齐前端 `inferColumnDefs` 的启发式：URL→link/图片→image、
/// ISO 日期→date、数字右对齐）。
fn infer_column(field: &str, sample: &Value) -> Value {
    let (ty, align) = match sample {
        Value::Bool(_) => ("boolean", "left"),
        Value::Number(_) => ("number", "right"),
        Value::String(text) => {
            let lower = text.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") || text.starts_with('/')
            {
                let is_image = ["png", "jpg", "jpeg", "gif", "webp", "svg"]
                    .iter()
                    .any(|ext| lower.contains(&format!(".{ext}")));
                (if is_image { "image" } else { "link" }, "left")
            } else if is_iso_date(text) {
                ("date", "left")
            } else {
                ("text", "left")
            }
        }
        _ => ("text", "left"),
    };
    json!({ "field": field, "header": field, "type": ty, "align": align })
}

/// `YYYY-MM-DD` 开头的粗判（与前端正则同口径，不做完整日期校验）。
fn is_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit)
}

/// 归一行：`Value` 对象直接用；非对象按单列 `value` 包一层（前端二维/标量分支的等价形态）。
fn as_row(value: &Value) -> Value {
    match value {
        Value::Object(_) => value.clone(),
        other => json!({ "value": other.clone() }),
    }
}

/// 把进入的数据归一成 `(行, 由数据推断出的列)`。无法当表处理返回 `Err`（如实报错）。
pub fn normalize_rows(data: &Value) -> Result<(Vec<Value>, Vec<Value>), String> {
    match data {
        Value::Null => Ok((Vec::new(), Vec::new())),
        Value::Array(items) => {
            if items.is_empty() {
                return Ok((Vec::new(), Vec::new()));
            }
            // 二维数组：列序编号成字段名（前端二维分支的可用化处理——它给的是 headers 空 + rows）
            if items.iter().all(Value::is_array) {
                let width = items
                    .iter()
                    .filter_map(Value::as_array)
                    .map(Vec::len)
                    .max()
                    .unwrap_or(0);
                let columns: Vec<Value> = (0..width)
                    .map(|i| {
                        json!({
                            "field": format!("c{}", i + 1),
                            "header": format!("字段{}", i + 1),
                            "type": "text",
                            "align": "left"
                        })
                    })
                    .collect();
                let rows = items
                    .iter()
                    .filter_map(Value::as_array)
                    .map(|cells| {
                        let mut row = Map::new();
                        for (i, cell) in cells.iter().enumerate() {
                            row.insert(format!("c{}", i + 1), cell.clone());
                        }
                        Value::Object(row)
                    })
                    .collect();
                return Ok((rows, columns));
            }
            let rows: Vec<Value> = items.iter().map(as_row).collect();
            let sample = rows.first().cloned().unwrap_or(Value::Null);
            Ok((rows, infer_from_sample(&sample)))
        }
        Value::Object(map) => {
            // {columns:[…], data:[…]} / {columns:[…], rows:[…]}：认列定义
            if let Some(raw_columns) = map.get("columns").and_then(Value::as_array) {
                let columns: Vec<Value> = raw_columns.iter().filter_map(normalize_column).collect();
                if let Some(data) = map.get("data").and_then(Value::as_array) {
                    return Ok((data.iter().map(as_row).collect(), columns));
                }
                if let Some(rows) = map.get("rows").and_then(Value::as_array) {
                    // 旧版二维行：按列序映射到字段名
                    let fields: Vec<String> = columns
                        .iter()
                        .filter_map(|c| c.get("field").and_then(Value::as_str).map(String::from))
                        .collect();
                    let rows = rows
                        .iter()
                        .map(|r| match r {
                            Value::Object(_) => r.clone(),
                            Value::Array(cells) => {
                                let mut row = Map::new();
                                for (i, cell) in cells.iter().enumerate() {
                                    let field = fields
                                        .get(i)
                                        .cloned()
                                        .unwrap_or_else(|| format!("c{}", i + 1));
                                    row.insert(field, cell.clone());
                                }
                                Value::Object(row)
                            }
                            other => json!({ "value": other.clone() }),
                        })
                        .collect();
                    return Ok((rows, columns));
                }
                return Ok((Vec::new(), columns));
            }
            // 单条记录 → 「字段 / 值」两列（前端同款降级形态），保证一条记录也能上画面
            let scalar_entries: Vec<(&String, &Value)> = map
                .iter()
                .filter(|(_, v)| !v.is_object() && !v.is_array())
                .collect();
            if !scalar_entries.is_empty() {
                let rows: Vec<Value> = scalar_entries
                    .into_iter()
                    .map(|(k, v)| json!({ "field": k, "value": v.clone() }))
                    .collect();
                let columns = vec![
                    json!({"field":"field","header":"字段","type":"text","align":"left"}),
                    json!({"field":"value","header":"值","type":"text","align":"left"}),
                ];
                return Ok((rows, columns));
            }
            // 全嵌套对象：当单行处理（一行多列，最贴近数据原貌）
            let row = Value::Object(map.clone());
            let columns = infer_from_sample(&row);
            Ok((vec![row], columns))
        }
        // 标量/字符串：既可能是 JSON 文本也可能压根不是表数据
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.starts_with('[') || trimmed.starts_with('{') {
                match serde_json::from_str::<Value>(trimmed) {
                    Ok(parsed) => normalize_rows(&parsed),
                    Err(err) => Err(format!("表格数据声明是 JSON 但解析失败：{err}")),
                }
            } else {
                Ok((
                    vec![json!({ "value": text.clone() })],
                    vec![json!({"field":"value","header":"值","type":"text","align":"left"})],
                ))
            }
        }
        Value::Number(_) | Value::Bool(_) => Ok((
            vec![json!({ "value": data.clone() })],
            vec![json!({"field":"value","header":"值","type":"text","align":"left"})],
        )),
    }
}

fn infer_from_sample(sample: &Value) -> Vec<Value> {
    let Some(map) = sample.as_object() else {
        return Vec::new();
    };
    map.iter()
        .map(|(field, value)| infer_column(field, value))
        .collect()
}

/// 合并列定义：面板优先（同 `mergeColumnDefs`），数据里多出来的字段追加在末尾。
pub fn merge_columns(configured: Vec<Value>, inferred: Vec<Value>) -> Vec<Value> {
    if configured.is_empty() {
        return inferred;
    }
    let configured_fields: BTreeSet<String> = configured
        .iter()
        .filter_map(|c| c.get("field").and_then(Value::as_str).map(String::from))
        .collect();
    let mut merged = configured;
    for col in inferred {
        let field = col.get("field").and_then(Value::as_str).unwrap_or("");
        if field.is_empty() || configured_fields.contains(field) {
            continue;
        }
        merged.push(col);
    }
    merged
}

/// 页面标题：面板 `title` 支持 `${payload.xxx}` 模板；空则不输出该字段。
fn title_of(node: &RuntimeNode, msg: &Value) -> Option<String> {
    node.config
        .get("title")
        .and_then(Value::as_str)
        .map(|tpl| expand_template(tpl, msg).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn page_size_of(node: &RuntimeNode) -> u64 {
    node.config
        .get("pageSize")
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_PAGE_SIZE)
        .min(MAX_TABLE_ROWS as u64)
}

fn data_path_of(node: &RuntimeNode) -> String {
    node.config
        .get("dataPath")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "payload".to_string())
}

/// 组装画面表格补丁（纯函数：入参只决定输出，便于单测）。
pub fn build_table_message(node: &RuntimeNode, msg: &Value) -> FlowResult<Value> {
    let path = data_path_of(node);
    let data = path_get(msg, &path);
    let (all_rows, inferred) = normalize_rows(&data).map_err(|err| {
        FlowError::Config(format!(
            "表格数据无法归一（dataPath={path}）：{err}；请让上游产出对象数组或 {{columns,data}}"
        ))
    })?;
    let total = all_rows.len();
    let truncated = total > MAX_TABLE_ROWS;
    let data: Vec<Value> = all_rows.into_iter().take(MAX_TABLE_ROWS).collect();
    let columns = merge_columns(config_columns(node), inferred);

    let mut out = Map::new();
    out.insert("ui".into(), json!({ "kind": "table" }));
    out.insert("columns".into(), Value::Array(columns));
    out.insert("data".into(), Value::Array(data));
    out.insert("total".into(), json!(total));
    out.insert("truncated".into(), json!(truncated));
    out.insert("pageSize".into(), json!(page_size_of(node)));
    out.insert(
        "emptyText".into(),
        json!(
            node.config
                .get("emptyText")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_EMPTY_TEXT)
        ),
    );
    out.insert("ts".into(), json!(now_ms()));
    if let Some(title) = title_of(node, msg) {
        out.insert("title".into(), json!(title));
    }
    // 原消息保留：画面要拿其它字段（或下游调试）时不必再串一条支线。
    out.insert("payload".into(), msg.clone());
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------- 执行体

pub struct UiTableExec;

#[async_trait]
impl NodeExecutor for UiTableExec {
    fn handles(&self) -> &'static str {
        "idaq-ui-table"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Display
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let message = build_table_message(node, &payload)?;
        let rows = message
            .get("data")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let cols = message
            .get("columns")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        tracing::debug!(node = %node.id, rows, cols, "flow table sink");
        Ok(TransformOut::Value(message))
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let rows = value.get("data").and_then(Value::as_array).map(Vec::len)?;
        let cols = value
            .get("columns")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let truncated = value
            .get("truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let total = value.get("total").and_then(Value::as_u64).unwrap_or(rows as u64);
        if truncated {
            Some(format!("表格 {rows}/{total} 行 · {cols} 列（已截断）"))
        } else {
            Some(format!("表格 {rows} 行 · {cols} 列"))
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
            id: "t1".into(),
            kind: NodeKind::Display,
            wires: Vec::new(),
            config,
            deps: HashMap::new(),
        }
    }

    #[test]
    fn object_array_rows_infer_columns_from_first_row() {
        let out = build_table_message(
            &node(json!({})),
            &json!({ "payload": [
                {"temp": 21.5, "ts": "2026-12-14T10:00:00Z", "ok": true},
                {"temp": 22.0, "ts": "2026-12-14T10:00:01Z", "ok": false}
            ]}),
        )
        .expect("对象数组应可归一");
        assert_eq!(out["ui"]["kind"], "table");
        assert_eq!(out["total"], 2);
        assert_eq!(out["truncated"], false);
        let columns = out["columns"].as_array().unwrap();
        let by_field = |f: &str| {
            columns
                .iter()
                .find(|c| c["field"] == f)
                .cloned()
                .unwrap_or(Value::Null)
        };
        assert_eq!(by_field("temp")["type"], "number");
        assert_eq!(by_field("temp")["align"], "right");
        assert_eq!(by_field("ts")["type"], "date", "ISO 日期应推断成 date");
        assert_eq!(by_field("ok")["type"], "boolean");
        // 原消息保留给画面/下游
        assert_eq!(out["payload"]["payload"][0]["temp"], 21.5);
    }

    #[test]
    fn panel_columns_win_and_extra_fields_are_appended() {
        let cfg = json!({
            "columns": [{"key": "temp", "label": "温度", "unit": "℃", "precision": 1}],
            "title": "1# 机组 ${payload.0.unit}",
            "pageSize": 5,
            "emptyText": "无数据"
        });
        let out = build_table_message(
            &node(cfg),
            &json!({ "payload": [{"temp": 21.55, "humi": 44, "unit": "A"}] }),
        )
        .unwrap();
        let columns = out["columns"].as_array().unwrap();
        assert_eq!(columns[0]["field"], "temp", "key 折成 field");
        assert_eq!(columns[0]["header"], "温度", "label 折成 header");
        assert_eq!(columns[0]["format"], "1", "precision 折成前端认的 format");
        assert_eq!(columns[0]["unit"], "℃");
        assert!(
            columns.iter().any(|c| c["field"] == "humi"),
            "数据里有、面板没配的字段要追加，不能丢列"
        );
        assert_eq!(out["title"], "1# 机组 A", "标题模板按消息路径展开");
        assert_eq!(out["pageSize"], 5);
        assert_eq!(out["emptyText"], "无数据");
    }

    #[test]
    fn columns_json_string_is_parsed() {
        let cfg = json!({ "columns": "temp:温度:number,humi:湿度" });
        let out = build_table_message(&node(cfg), &json!({"payload": [{"temp": 1, "humi": 2}]}))
            .unwrap();
        let columns = out["columns"].as_array().unwrap();
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0]["field"], "temp");
        assert_eq!(columns[0]["header"], "温度");
        assert_eq!(columns[0]["type"], "number");
        assert_eq!(columns[1]["header"], "湿度");
    }

    #[test]
    fn explicit_columns_and_data_model_is_accepted() {
        let out = build_table_message(
            &node(json!({})),
            &json!({"payload": {"columns": [{"field": "a", "header": "甲"}], "data": [{"a": 1}]}}),
        )
        .unwrap();
        assert_eq!(out["data"][0]["a"], 1);
        assert_eq!(out["columns"][0]["header"], "甲");
    }

    #[test]
    fn legacy_rows_are_mapped_onto_declared_fields() {
        let out = build_table_message(
            &node(json!({})),
            &json!({"payload": {"columns": [{"field": "a"}, {"field": "b"}], "rows": [[1, 2]]}}),
        )
        .unwrap();
        assert_eq!(out["data"][0]["a"], 1);
        assert_eq!(out["data"][0]["b"], 2);
    }

    #[test]
    fn single_record_becomes_field_value_table() {
        let out = build_table_message(&node(json!({})), &json!({"payload": {"a": 1, "b": "x"}}))
            .unwrap();
        assert_eq!(out["data"].as_array().unwrap().len(), 2);
        assert_eq!(out["columns"][0]["header"], "字段");
        assert_eq!(out["columns"][1]["header"], "值");
    }

    #[test]
    fn json_text_payload_is_parsed() {
        let out = build_table_message(
            &node(json!({})),
            &json!({"payload": "[{\"a\":1},{\"a\":2}]"}),
        )
        .unwrap();
        assert_eq!(out["total"], 2);
    }

    #[test]
    fn matrix_rows_get_numbered_fields() {
        let out = build_table_message(&node(json!({})), &json!({"payload": [[1, 2], [3]]}))
            .unwrap();
        assert_eq!(out["columns"][0]["field"], "c1");
        assert_eq!(out["data"][1]["c1"], 3);
        assert!(out["data"][1].get("c2").is_none(), "缺列不补 null");
    }

    #[test]
    fn custom_data_path_is_honoured() {
        let out = build_table_message(
            &node(json!({"dataPath": "payload.rows"})),
            &json!({"payload": {"rows": [{"a": 1}]}}),
        )
        .unwrap();
        assert_eq!(out["total"], 1);
    }

    #[test]
    fn rows_are_truncated_with_flag() {
        let rows: Vec<Value> = (0..(MAX_TABLE_ROWS + 3)).map(|i| json!({"i": i})).collect();
        let out = build_table_message(&node(json!({})), &json!({ "payload": rows })).unwrap();
        assert_eq!(out["data"].as_array().unwrap().len(), MAX_TABLE_ROWS);
        assert_eq!(out["total"], MAX_TABLE_ROWS + 3);
        assert_eq!(out["truncated"], true);
    }

    #[test]
    fn empty_payload_yields_empty_table_not_error() {
        let out = build_table_message(&node(json!({})), &json!({"payload": []})).unwrap();
        assert_eq!(out["total"], 0);
        assert!(out["columns"].as_array().unwrap().is_empty());
        assert_eq!(out["emptyText"], DEFAULT_EMPTY_TEXT);
    }

    #[test]
    fn broken_json_text_is_a_config_error() {
        let err = build_table_message(&node(json!({})), &json!({"payload": "[{oops"}))
            .expect_err("声明是 JSON 但解析失败必须报错，不能静默出空表");
        assert!(err.to_string().contains("解析失败"));
    }

    #[test]
    fn status_text_reports_rows_and_columns() {
        let exec = UiTableExec;
        let out = TransformOut::Value(
            build_table_message(&node(json!({})), &json!({"payload": [{"a": 1}, {"a": 2}]}))
                .unwrap(),
        );
        let text = exec.success_status(&node(json!({})), &out).unwrap();
        assert_eq!(text, "表格 2 行 · 1 列");
    }

    #[test]
    fn node_is_a_display_sink_with_no_output_port() {
        let exec = UiTableExec;
        assert_eq!(exec.handles(), "idaq-ui-table");
        assert_eq!(exec.kind(), NodeKind::Display);
        assert_eq!(exec.io_period_ms(&node(json!({}))), None);
    }
}