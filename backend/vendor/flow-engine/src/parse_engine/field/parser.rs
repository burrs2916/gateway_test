//! 字段解析器模块
//! 
//! 根据 fieldSchema 解析通用字段和变长字段

use crate::parse_engine::encoding::{EncodingType, EncodingHandlerRegistry, DecodedValue};
use crate::parse_engine::field::{FieldDefinition, DataFieldDefinition, ParsedCommonFields, ParsedFieldValue, FieldLength};

/// 字段解析器
pub struct FieldParser {
    encoding_registry: EncodingHandlerRegistry,
}

impl FieldParser {
    pub fn new() -> Self {
        Self {
            encoding_registry: EncodingHandlerRegistry::new(),
        }
    }
    
    fn detect_encoding(data: &[u8]) -> EncodingType {
        if data.is_empty() {
            return EncodingType::Raw;
        }
        
        let is_all_printable = data.iter().all(|&b| b >= 0x20 && b <= 0x7E);
        let is_all_hex_digits = data.iter().all(|&b| {
            (b >= 0x30 && b <= 0x39) ||  // 0-9
            (b >= 0x41 && b <= 0x46) ||  // A-F
            (b >= 0x61 && b <= 0x66)     // a-f
        });
        
        if is_all_printable {
            EncodingType::Ascii
        } else if data.len() == 4 && is_all_hex_digits {
            EncodingType::Uint
        } else if data.len() == 4 {
            EncodingType::Ipv4
        } else if data.len() == 6 {
            EncodingType::Mac
        } else {
            EncodingType::Hex
        }
    }
    
    fn decode_as_hex(data: &[u8], length: usize) -> DecodedValue {
        let raw = data.iter().take(length).cloned().collect::<Vec<_>>();
        let display = raw.iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");
        DecodedValue::new(raw, display)
    }
    
    pub fn decode(&self, data: &[u8], encoding: &EncodingType, length: usize) -> Result<DecodedValue, String> {
        self.encoding_registry.decode(data, encoding, length)
    }
    
    pub fn parse_common_fields(
        &self,
        data: &[u8],
        common_fields: &[FieldDefinition],
    ) -> Result<ParsedCommonFields, String> {
        let mut fields = std::collections::HashMap::new();
        
        for field_def in common_fields {
            let length = match &field_def.length {
                FieldLength::Fixed(len) => *len,
                FieldLength::Variable { .. } => data.len().saturating_sub(field_def.offset),
            };
            
            if field_def.offset >= data.len() {
                tracing::warn!(
                    "字段 {} 偏移量 {} 超出数据范围 {}",
                    field_def.name, field_def.offset, data.len()
                );
                continue;
            }
            
            let field_data = &data[field_def.offset..];
            
            let decoded_value = if let Some(encoding_str) = &field_def.encoding {
                if let Some(encoding_type) = EncodingType::from_str(encoding_str) {
                    match self.encoding_registry.decode(field_data, &encoding_type, length) {
                        Ok(decoded) => decoded,
                        Err(e) => {
                            tracing::warn!("解码字段 {} 失败: {}, 使用默认值", field_def.name, e);
                            if let Some(ref default_val) = field_def.default_value {
                                DecodedValue::new(default_val.as_bytes().to_vec(), default_val.clone())
                            } else {
                                Self::decode_as_hex(field_data, length)
                            }
                        }
                    }
                } else {
                    Self::decode_as_hex(field_data, length)
                }
            } else {
                let detected_encoding = Self::detect_encoding(field_data);
                match self.encoding_registry.decode(field_data, &detected_encoding, length) {
                    Ok(decoded) => decoded,
                    Err(_) => Self::decode_as_hex(field_data, length),
                }
            };
            
            fields.insert(
                field_def.name.clone(),
                ParsedFieldValue {
                    value: decoded_value,
                },
            );
        }
        
        Ok(ParsedCommonFields {
            fields,
            raw_data: data.to_vec(),
        })
    }
    
    pub fn parse_data_field(
        &self,
        data: &[u8],
        data_field: &DataFieldDefinition,
        length_from_value: Option<usize>,
    ) -> Result<Vec<u8>, String> {
        let offset = data_field.offset;
        
        if offset >= data.len() {
            return Err(format!("数据字段偏移量 {} 超出数据范围", offset));
        }
        
        let length = match data_field.get_length() {
            FieldLength::Fixed(len) => len,
            FieldLength::Variable { .. } => {
                if data_field.length_from.is_some() {
                    length_from_value.unwrap_or_else(|| data.len() - offset)
                } else {
                    data.len() - offset
                }
            }
        };
        
        let end = std::cmp::min(offset + length, data.len());
        
        Ok(data[offset..end].to_vec())
    }
}

impl Default for FieldParser {
    fn default() -> Self {
        Self::new()
    }
}
