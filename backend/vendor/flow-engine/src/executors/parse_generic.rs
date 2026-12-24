//! 通用帧解析执行器（E3.1c，2026-12-03）。
//!
//! 把 parse_engine（帧识别 5 种 + SchemaParser 字段解析）接入流程引擎：
//! 节点 config 携带 `frameDetection` + 帧参数 + `schema`（DataSchema）+ `fieldSchema`
//! （enumDefinitions 等类型包数据），输入 hex 帧串，输出解析后的 JSON 对象。
//!
//! 「解析规则即数据」——执行器零业务语义：sensorType 之类查表全部由 fieldSchema 的
//! enum / bit_pattern 数据表达（业务规则进类型包）。
//!
//! 失败语义：坏帧 / schema 解析失败 → `TransformOut::Drop(reason)`（不静默、进日志、
//! 不向下游传 Null 污染链路）；schema 配置缺失 → Err（节点配置问题，引擎 warn）。

use serde_json::Value;

use super::super::graph::RuntimeNode;
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};
use crate::parse_engine::field::DataFieldDefinition;
use crate::parse_engine::frame::{FrameParserConfig, FrameParserFactory};
use crate::parse_engine::{DataParser, DataSchema, FieldSchema, SchemaParser};

pub struct ParseGenericExec;

/// 从 payload 中提取帧字节：
/// - 字符串 → hex（容许空格/横杠分隔）
/// - 对象 → 取 `payload` / `data` 键的 hex 串
/// - 数组 → 逐元素按 u8 取
fn extract_frame_bytes(payload: &Value) -> Option<Vec<u8>> {
    match payload {
        Value::String(s) => Some(hex_to_bytes(s)),
        Value::Object(obj) => obj
            .get("payload")
            .or_else(|| obj.get("data"))
            .and_then(|v| v.as_str())
            .map(hex_to_bytes),
        Value::Array(items) => Some(
            items
                .iter()
                .filter_map(|v| v.as_u64().map(|n| n as u8))
                .collect(),
        ),
        _ => None,
    }
}

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    let hex: String = hex.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (0..hex.len())
        .step_by(2)
        .filter(|&i| i + 2 <= hex.len())
        .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
}

fn hex_to_vec(hex: &str) -> Vec<u8> {
    hex_to_bytes(hex)
}

/// 从帧内读长度域（大端/小端），供 header_length 模式推算数据区长度。
fn read_length_field(data: &[u8], offset: u32, width: u32, big_endian: bool) -> Option<usize> {
    let start = offset as usize;
    let width = width.max(1) as usize;
    let end = start.checked_add(width)?;
    if end > data.len() {
        return None;
    }
    let slice = &data[start..end];
    let value = if big_endian {
        slice.iter().fold(0usize, |acc, b| (acc << 8) | *b as usize)
    } else {
        slice.iter().rev().fold(0usize, |acc, b| (acc << 8) | *b as usize)
    };
    Some(value)
}

/// 组装帧解析配置 + 数据区定义（通用帧语义：header/trailer 剥离、固定长度、
/// 定界符、长度域读取；json 模式由 JsonParser 自处理，无需 data_field）。
///
/// 编辑器侧 camelCase config 键：frameDetection / headerHex / trailerHex /
/// lengthFieldOffset / lengthFieldLength / byteOrder / fixedDataLength / delimiter。
fn build_frame_config(node: &RuntimeNode, data: &[u8]) -> Option<FrameParserConfig> {
    let data_len = data.len();
    let detection = str_cfg(node, "frameDetection")?;
    let header_bytes = str_cfg(node, "headerHex").map(|ref h| hex_to_vec(h)).unwrap_or_default();
    let trailer_bytes = str_cfg(node, "trailerHex").map(|ref h| hex_to_vec(h)).unwrap_or_default();
    let big_endian = str_cfg(node, "byteOrder")
        .map(|b| !b.eq_ignore_ascii_case("little"))
        .unwrap_or(true);

    // 数据区（body）的起止：按帧语义推算，交给 parse_engine 的 DataFieldDefinition 表达。
    let (body_offset, body_length) = match detection.as_str() {
        "header_trailer" => (
            header_bytes.len(),
            data_len
                .saturating_sub(header_bytes.len() + trailer_bytes.len()),
        ),
        "fixed_length" => (0, num_cfg(node, "fixedDataLength").unwrap_or(0.0) as usize),
        "delimiter" => {
            let delim = str_cfg(node, "delimiter").unwrap_or_default();
            let delim_bytes = hex_to_vec(&delim);
            let pos = if delim_bytes.is_empty() {
                data_len
            } else {
                data
                    .windows(delim_bytes.len())
                    .position(|w| w == delim_bytes.as_slice())
                    .unwrap_or(data_len)
            };
            (0, pos)
        }
        "header_length" => {
            let lfo = num_cfg(node, "lengthFieldOffset").unwrap_or(0.0) as u32;
            let lfl = num_cfg(node, "lengthFieldLength").unwrap_or(2.0) as u32;
            let payload_len = read_length_field(data, lfo, lfl, big_endian).unwrap_or(0);
            (
                header_bytes.len(),
                payload_len.min(data_len.saturating_sub(header_bytes.len())),
            )
        }
        // json 等其他模式：整包交给 JsonParser，data_field 由其自行产出。
        _ => (0, data_len),
    };

    Some(FrameParserConfig {
        frame_detection: Some(detection),
        header_hex: str_cfg(node, "headerHex"),
        header_length: None,
        trailer_hex: str_cfg(node, "trailerHex"),
        length_field_offset: None,
        length_field_length: None,
        byte_order: str_cfg(node, "byteOrder"),
        fixed_data_length: None,
        delimiter: str_cfg(node, "delimiter"),
        field_schema: Some(crate::parse_engine::frame::FieldSchemaConfig {
            common_fields: vec![],
            data_field: Some(DataFieldDefinition {
                name: "data".into(),
                offset: body_offset,
                length: Some(crate::parse_engine::field::FieldLength::Fixed(body_length)),
                length_from: None,
                field_type: None,
                encoding: None,
            }),
        }),
        json_command_field: str_cfg(node, "jsonCommandField"),
        json_data_field: str_cfg(node, "jsonDataField"),
    })
}

fn str_cfg(node: &RuntimeNode, key: &str) -> Option<String> {
    node.config.get(key).and_then(|v| v.as_str()).map(String::from)
}

fn num_cfg(node: &RuntimeNode, key: &str) -> Option<f64> {
    node.config.get(key).and_then(|v| v.as_f64())
}

impl NodeExecutor for ParseGenericExec {
    fn handles(&self) -> &'static str {
        "idaq-parse-generic"
    }

    fn kind(&self) -> crate::graph::NodeKind {
        crate::graph::NodeKind::Pass
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        // 1. 帧字节提取：拿不到原始字节说明上游消息形状不对——Drop 不静默。
        let bytes = match extract_frame_bytes(&payload) {
            Some(b) if !b.is_empty() => b,
            _ => {
                return Ok(TransformOut::Drop(
                    "payload 不含可识别的帧数据（期望 hex 字符串或 {payload: hex}）".into(),
                ))
            }
        };

        // 2. 帧识别（可选）：配置了 frameDetection 才拆帧，否则整包进 schema 解析。
        let body: Vec<u8> = match build_frame_config(node, &bytes) {
            Some(cfg) => {
                let parsed = FrameParserFactory::new().parse(&bytes, &cfg);
                if !parsed.success {
                    return Ok(TransformOut::Drop(format!(
                        "帧识别失败: {}",
                        parsed.error.unwrap_or_else(|| "unknown".into())
                    )));
                }
                parsed.data_field
            }
            None => bytes,
        };

        // 3. schema 配置读取：schema 缺失是节点配置问题 → Err（引擎 warn，非数据问题）。
        let schema: DataSchema = serde_json::from_value(
            node.config
                .get("schema")
                .cloned()
                .ok_or_else(|| FlowError::Config("缺少 schema（DataSchema）配置".into()))?,
        )
        .map_err(|e| FlowError::Config(format!("schema 配置无法解析: {e}")))?;

        let field_schema: Option<FieldSchema> = match node.config.get("fieldSchema") {
            Some(v) if !v.is_null() => Some(
                serde_json::from_value(v.clone())
                    .map_err(|e| FlowError::Config(format!("fieldSchema 配置无法解析: {e}")))?,
            ),
            _ => None,
        };

        // 4. 字段解析（enum / bit_pattern 查表全部由 fieldSchema 数据驱动）。
        let parser = SchemaParser::new().with_field_schema(field_schema);
        let result = parser.parse(&body, &schema);

        if !result.success {
            return Ok(TransformOut::Drop(format!(
                "schema 解析失败: {}",
                result.error.unwrap_or_else(|| "unknown".into())
            )));
        }

        // JSON 帧模式：data_field 已是 JSON 体时直接透出；其余输出解析对象。
        let out = result.data.unwrap_or(Value::Null);
        tracing::info!(node = %node.id, bytes = body.len(), "flow parse-generic ok");
        Ok(TransformOut::Value(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(config: serde_json::Map<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "p1".into(),
            kind: crate::graph::NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    #[test]
    fn parses_header_trailer_frame_with_enum_lookup() {
        // 等价原业务测试：header_trailer 帧 + uint 字段 + enum 查表（类型包数据）。
        let mut cfg = serde_json::Map::new();
        cfg.insert("frameDetection".into(), json!("header_trailer"));
        cfg.insert("headerHex".into(), json!("AA55"));
        cfg.insert("trailerHex".into(), json!("55AA"));
        cfg.insert(
            "schema".into(),
            json!({
                "type": "object",
                "fields": [
                    {"name": "sensorType", "length": 1, "offset": 0, "encoding": "uint"}
                ]
            }),
        );
        cfg.insert(
            "fieldSchema".into(),
            json!({
                "enumDefinitions": {
                    "sensorType": {
                        "description": "传感器类型",
                        "values": {"5": "粉尘传感器"}
                    }
                }
            }),
        );

        let exec = ParseGenericExec;
        // AA55 | 05 | 55AA
        let payload = json!("AA 55 05 55 AA");
        let out = exec.transform(&node(cfg), payload).unwrap();
        match out {
            TransformOut::Value(v) => {
                assert_eq!(
                    v["sensorType"],
                    json!({"raw": "5", "description": "粉尘传感器"})
                );
            }
            other => panic!("期望解析成功，实际 {other:?}"),
        }
    }

    #[test]
    fn drops_unrecognizable_payload() {
        let mut cfg = serde_json::Map::new();
        cfg.insert("frameDetection".into(), json!("fixed_length"));
        cfg.insert("fixedDataLength".into(), json!(2));
        cfg.insert(
            "schema".into(),
            json!({"type": "object", "fields": [{"name": "a", "length": 2, "offset": 0, "encoding": "uint"}]}),
        );
        let exec = ParseGenericExec;
        // 坏帧：trailer 前数据不足 → 帧识别失败 → Drop
        let out = exec.transform(&node(cfg), json!("ZZ")).unwrap();
        assert!(matches!(out, TransformOut::Drop(_)));
    }

    #[test]
    fn missing_schema_is_config_error() {
        let exec = ParseGenericExec;
        let err = exec
            .transform(&node(serde_json::Map::new()), json!("AA55"))
            .unwrap_err();
        assert!(err.to_string().contains("schema"));
    }
}
