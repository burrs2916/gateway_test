//! 基于帧头+长度字段的解析器

use crate::parse_engine::field::FieldParser;
use crate::parse_engine::frame::{FrameParserConfig, ParsedFrame, FrameParser, ByteOrder, read_multi_byte_value, parse_common_fields};

pub struct HeaderLengthParser {
    field_parser: FieldParser,
}

impl HeaderLengthParser {
    pub fn new() -> Self {
        Self {
            field_parser: FieldParser::new(),
        }
    }
}

impl FrameParser for HeaderLengthParser {
    fn parse_frame(&self, data: &[u8], config: &FrameParserConfig) -> ParsedFrame {
        let header = config.header_hex.as_ref()
            .and_then(|h| {
                let header_bytes = crate::parse_engine::frame::hex_to_bytes(h);
                if header_bytes.is_empty() {
                    None
                } else {
                    if let Some(pos) = data.windows(header_bytes.len())
                        .position(|w| w == &header_bytes[..])
                    {
                        Some(data[pos..pos+header_bytes.len()].to_vec())
                    } else {
                        None
                    }
                }
        });
        
        let common_fields = parse_common_fields(&self.field_parser, data, &config.field_schema);
        
        let data_field = if let Some(schema) = &config.field_schema {
            if let Some(df) = &schema.data_field {
                let byte_order = config.byte_order.as_deref()
                    .map(ByteOrder::from_str)
                    .unwrap_or(ByteOrder::BigEndian);
                
                let length_from_value = if let (Some(offset), Some(length)) = (
                    config.length_field_offset,
                    config.length_field_length
                ) {
                    read_multi_byte_value(data, offset as usize, length as usize, byte_order)
                } else {
                    None
                };
                
                self.field_parser.parse_data_field(data, df, length_from_value)
                    .unwrap_or_else(|e| {
                        tracing::warn!("解析数据区失败: {}", e);
                        vec![]
                    })
            } else {
                vec![]
            }
        } else {
            vec![]
        };
        
        ParsedFrame {
            header,
            common_fields,
            data_field,
            trailer: None,
            success: true,
            error: None,
        }
    }

    fn name(&self) -> &str {
        "header_length"
    }

    fn description(&self) -> &str {
        "基于帧头+长度字段的解析器"
    }
}
