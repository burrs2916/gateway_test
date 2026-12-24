//! 帧解析模块
//! 
//! 根据帧识别方式（frameDetection）解析数据帧

use serde::{Deserialize, Serialize};
use crate::parse_engine::field::{FieldDefinition, DataFieldDefinition, ParsedCommonFields};

pub mod traits;
pub mod registry;
pub mod factory;
pub mod header_trailer;
pub mod header_length;
pub mod fixed_length;
pub mod delimiter;
pub mod json;

pub use traits::FrameParser;
pub use factory::FrameParserFactory;
pub use registry::FrameParserRegistry;

/// 帧识别方式
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FrameDetectionMode {
    HeaderTrailer,
    HeaderLength,
    FixedLength,
    Delimiter,
    Json,
    Custom,
    Unknown,
}

impl FrameDetectionMode {
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "header_trailer" => FrameDetectionMode::HeaderTrailer,
            "header_length" => FrameDetectionMode::HeaderLength,
            "fixed_length" => FrameDetectionMode::FixedLength,
            "delimiter" => FrameDetectionMode::Delimiter,
            "json" => FrameDetectionMode::Json,
            "custom" => FrameDetectionMode::Custom,
            _ => FrameDetectionMode::Unknown,
        }
    }
}

/// 帧解析配置（来自云端 parser 配置）
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FrameParserConfig {
    #[serde(default)]
    pub frame_detection: Option<String>,
    #[serde(default)]
    pub header_hex: Option<String>,
    #[serde(default)]
    pub header_length: Option<u32>,
    #[serde(default)]
    pub trailer_hex: Option<String>,
    #[serde(default)]
    pub length_field_offset: Option<u32>,
    #[serde(default)]
    pub length_field_length: Option<u32>,
    #[serde(default)]
    pub byte_order: Option<String>,
    #[serde(default)]
    pub fixed_data_length: Option<u32>,
    #[serde(default)]
    pub delimiter: Option<String>,
    #[serde(default)]
    pub field_schema: Option<FieldSchemaConfig>,
    #[serde(default)]
    pub json_command_field: Option<String>,
    #[serde(default)]
    pub json_data_field: Option<String>,
}

/// 字段解析规则配置
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FieldSchemaConfig {
    #[serde(default)]
    pub common_fields: Vec<FieldDefinition>,
    #[serde(default)]
    pub data_field: Option<DataFieldDefinition>,
}

/// 帧解析结果
#[derive(Debug, Clone)]
pub struct ParsedFrame {
    pub header: Option<Vec<u8>>,
    pub common_fields: ParsedCommonFields,
    pub data_field: Vec<u8>,
    pub trailer: Option<Vec<u8>>,
    pub success: bool,
    pub error: Option<String>,
}

pub fn hex_to_bytes(hex: &str) -> Vec<u8> {
    let hex = hex.replace(" ", "").replace("-", "");
    let mut bytes = Vec::new();
    
    for i in (0..hex.len()).step_by(2) {
        if i + 2 <= hex.len() {
            if let Ok(byte) = u8::from_str_radix(&hex[i..i+2], 16) {
                bytes.push(byte);
            }
        }
    }
    
    bytes
}

/// 字节序枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteOrder {
    BigEndian,
    LittleEndian,
}

impl ByteOrder {
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "little" | "le" => ByteOrder::LittleEndian,
            _ => ByteOrder::BigEndian,
        }
    }
}

/// 从字节数组中读取多字节值
///
/// # 参数
/// - `data`: 原始数据
/// - `offset`: 起始偏移量
/// - `length`: 字节数
/// - `byte_order`: 字节序
///
/// # 返回
/// 读取的值（如果偏移和长度有效）
pub fn read_multi_byte_value(data: &[u8], offset: usize, length: usize, byte_order: ByteOrder) -> Option<usize> {
    if offset + length > data.len() {
        return None;
    }
    
    let mut value: usize = 0;
    match byte_order {
        ByteOrder::BigEndian => {
            for i in 0..length {
                value = (value << 8) | (data[offset + i] as usize);
            }
        }
        ByteOrder::LittleEndian => {
            for i in 0..length {
                value |= (data[offset + i] as usize) << (i * 8);
            }
        }
    }
    
    Some(value)
}

/// 解析通用字段
///
/// # 参数
/// - `field_parser`: 字段解析器
/// - `data`: 原始数据
/// - `field_schema`: 字段配置
///
/// # 返回
/// 解析后的通用字段
pub fn parse_common_fields(
    field_parser: &crate::parse_engine::field::FieldParser,
    data: &[u8],
    field_schema: &Option<FieldSchemaConfig>,
) -> ParsedCommonFields {
    if let Some(schema) = field_schema {
        if !schema.common_fields.is_empty() {
            return field_parser.parse_common_fields(data, &schema.common_fields)
                .unwrap_or_else(|e| {
                    tracing::warn!("解析通用字段失败: {}", e);
                    ParsedCommonFields {
                        fields: std::collections::HashMap::new(),
                        raw_data: data.to_vec(),
                    }
                });
        }
    }
    
    ParsedCommonFields {
        fields: std::collections::HashMap::new(),
        raw_data: data.to_vec(),
    }
}
