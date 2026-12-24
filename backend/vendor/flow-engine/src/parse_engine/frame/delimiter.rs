//! 分隔符解析器

use crate::parse_engine::field::FieldParser;
use crate::parse_engine::frame::{FrameParserConfig, ParsedFrame, FrameParser, parse_common_fields};

pub struct DelimiterParser {
    field_parser: FieldParser,
}

impl DelimiterParser {
    pub fn new() -> Self {
        Self {
            field_parser: FieldParser::new(),
        }
    }
}

impl FrameParser for DelimiterParser {
    fn parse_frame(&self, data: &[u8], config: &FrameParserConfig) -> ParsedFrame {
        let delimiter = config.delimiter.as_ref()
            .and_then(|d| {
                let delimiter_bytes = crate::parse_engine::frame::hex_to_bytes(d);
                if delimiter_bytes.is_empty() {
                    None
                } else {
                    if let Some(pos) = data.windows(delimiter_bytes.len())
                        .position(|w| w == &delimiter_bytes[..])
                    {
                        Some(data[pos..pos+delimiter_bytes.len()].to_vec())
                    } else {
                        None
                    }
                }
        });
        
        let common_fields = parse_common_fields(&self.field_parser, data, &config.field_schema);
        
        let data_field = if let Some(schema) = &config.field_schema {
            if let Some(df) = &schema.data_field {
                self.field_parser.parse_data_field(data, df, None)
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
            header: delimiter,
            common_fields,
            data_field,
            trailer: None,
            success: true,
            error: None,
        }
    }

    fn name(&self) -> &str {
        "delimiter"
    }

    fn description(&self) -> &str {
        "分隔符解析器"
    }
}
