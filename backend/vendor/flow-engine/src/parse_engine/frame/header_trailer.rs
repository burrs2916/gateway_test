//! 基于帧头+帧尾的解析器

use crate::parse_engine::field::FieldParser;
use crate::parse_engine::frame::{FrameParserConfig, ParsedFrame, hex_to_bytes, FrameParser, parse_common_fields};

pub struct HeaderTrailerParser {
    field_parser: FieldParser,
}

impl HeaderTrailerParser {
    pub fn new() -> Self {
        Self {
            field_parser: FieldParser::new(),
        }
    }
}

impl FrameParser for HeaderTrailerParser {
    fn parse_frame(&self, data: &[u8], config: &FrameParserConfig) -> ParsedFrame {
        // 查找 header 位置并提取 header
        let header = config.header_hex.as_ref()
            .and_then(|h| {
                let header_bytes = hex_to_bytes(h);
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
        
        // 注意：云端配置的偏移量是相对于完整帧数据（包含header）
        // 所以这里直接使用完整数据，不需要去除header
        tracing::debug!("🔍 帧解析: 数据长度={}, header={:?}, trailer={:?}", 
            data.len(), 
            header.as_ref().map(|h| format!("{:02X?}", h)),
            config.trailer_hex);
        
        let common_fields = parse_common_fields(&self.field_parser, data, &config.field_schema);
        
        let data_field = if let Some(schema) = &config.field_schema {
            if let Some(df) = &schema.data_field {
                tracing::debug!("📊 数据区配置: offset={}, length={:?}, type={:?}, length_from={:?}",
                    df.offset, df.length, df.field_type, df.length_from
                );
                
                let length_from_value = common_fields.fields.get("dataLength")
                    .and_then(|v| {
                        let raw = &v.value.raw;
                        if raw.len() >= 2 {
                            Some((raw[0] as usize) << 8 | raw[1] as usize)
                        } else if raw.len() == 1 {
                            Some(raw[0] as usize)
                        } else {
                            None
                        }
                    });
                
                tracing::debug!("📊 数据区长度: length_from_value={:?}", length_from_value);
                
                let result = self.field_parser.parse_data_field(data, df, length_from_value)
                    .unwrap_or_else(|e| {
                        tracing::warn!("解析数据区失败: {}", e);
                        vec![]
                    });
                
                let hex_str: String = result.iter()
                    .map(|b| format!("{:02X}", b))
                    .collect::<Vec<_>>()
                    .join(" ");
                tracing::debug!("📊 数据区提取结果: {} bytes, hex={}", result.len(), hex_str);
                result
            } else {
                tracing::warn!("⚠️ 未配置 data_field");
                vec![]
            }
        } else {
            tracing::warn!("⚠️ 未配置 field_schema");
            vec![]
        };
        
        let trailer = config.trailer_hex.as_ref()
            .and_then(|t| {
                let trailer_bytes = hex_to_bytes(t);
                if trailer_bytes.is_empty() {
                    None
                } else {
                    if let Some(pos) = data.windows(trailer_bytes.len())
                        .rposition(|w| w == &trailer_bytes[..])
                    {
                        Some(data[pos..pos+trailer_bytes.len()].to_vec())
                    } else {
                        None
                    }
                }
            });
        
        ParsedFrame {
            header,
            common_fields,
            data_field,
            trailer,
            success: true,
            error: None,
        }
    }

    fn name(&self) -> &str {
        "header_trailer"
    }

    fn description(&self) -> &str {
        "基于帧头+帧尾的解析器"
    }
}
