//! 固定长度解析器

use crate::parse_engine::field::FieldParser;
use crate::parse_engine::frame::{FrameParserConfig, ParsedFrame, FrameParser, parse_common_fields};

pub struct FixedLengthParser {
    field_parser: FieldParser,
}

impl FixedLengthParser {
    pub fn new() -> Self {
        Self {
            field_parser: FieldParser::new(),
        }
    }
}

impl FrameParser for FixedLengthParser {
    fn parse_frame(&self, data: &[u8], config: &FrameParserConfig) -> ParsedFrame {
        let common_fields = parse_common_fields(&self.field_parser, data, &config.field_schema);
        
        let data_field = if let Some(schema) = &config.field_schema {
            if let Some(df) = &schema.data_field {
                let length_from_value = config.fixed_data_length.map(|l| l as usize);
                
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
            header: None,
            common_fields,
            data_field,
            trailer: None,
            success: true,
            error: None,
        }
    }

    fn name(&self) -> &str {
        "fixed_length"
    }

    fn description(&self) -> &str {
        "固定长度解析器"
    }
}
