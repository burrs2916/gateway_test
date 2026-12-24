//! JSON 解析器

use crate::parse_engine::frame::{FrameParserConfig, ParsedFrame, FrameParser};

pub struct JsonParser;

impl JsonParser {
    pub fn new() -> Self {
        Self
    }
}

impl FrameParser for JsonParser {
    fn parse_frame(&self, data: &[u8], config: &FrameParserConfig) -> ParsedFrame {
        let json_str = String::from_utf8_lossy(data);
        
        if let Ok(json_value) = serde_json::from_str::<serde_json::Value>(&json_str) {
            let command_field = config.json_command_field.as_deref().unwrap_or("command");
            let data_field = config.json_data_field.as_deref().unwrap_or("data");
            
            let command_code = json_value.get(command_field)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            
            let data_bytes = json_value.get(data_field)
                .and_then(|v| {
                    if v.is_string() {
                        v.as_str().map(|s| s.as_bytes().to_vec())
                    } else if v.is_array() {
                        serde_json::to_vec(v).ok()
                    } else if v.is_object() {
                        serde_json::to_vec(v).ok()
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            
            let mut common_fields = std::collections::HashMap::new();
            if let Some(cmd) = command_code {
                common_fields.insert(
                    "commandCode".to_string(),
                    crate::parse_engine::field::ParsedFieldValue {
                        value: crate::parse_engine::encoding::DecodedValue::new(
                            cmd.as_bytes().to_vec(),
                            cmd.clone(),
                        ),
                    },
                );
            }
            
            ParsedFrame {
                header: None,
                common_fields: crate::parse_engine::field::ParsedCommonFields {
                    fields: common_fields,
                    raw_data: data.to_vec(),
                },
                data_field: data_bytes,
                trailer: None,
                success: true,
                error: None,
            }
        } else {
            ParsedFrame {
                header: None,
                common_fields: crate::parse_engine::field::ParsedCommonFields {
                    fields: std::collections::HashMap::new(),
                    raw_data: data.to_vec(),
                },
                data_field: vec![],
                trailer: None,
                success: false,
                error: Some("JSON 解析失败".to_string()),
            }
        }
    }

    fn name(&self) -> &str {
        "json"
    }

    fn description(&self) -> &str {
        "JSON 格式解析器"
    }
}
