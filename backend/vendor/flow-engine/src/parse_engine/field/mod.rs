//! 字段解析模块
//! 
//! 根据 fieldSchema 解析字段

use serde::{Deserialize, Serialize};
use crate::parse_engine::encoding::DecodedValue;

pub mod parser;

pub use parser::FieldParser;

/// 字段长度定义
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum FieldLength {
    Fixed(usize),
    Variable {
        length_from: String,
    },
}

/// 字段定义
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FieldDefinition {
    pub name: String,
    pub offset: usize,
    pub length: FieldLength,
    pub encoding: Option<String>,
    #[serde(default)]
    pub default_value: Option<String>,
}

/// 数据字段定义
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DataFieldDefinition {
    pub name: String,
    pub offset: usize,
    #[serde(default)]
    pub length: Option<FieldLength>,
    #[serde(default, rename = "lengthFrom")]
    pub length_from: Option<String>,
    #[serde(default, rename = "type")]
    pub field_type: Option<String>,
    #[serde(default)]
    pub encoding: Option<String>,
}

impl DataFieldDefinition {
    pub fn get_length(&self) -> FieldLength {
        if let Some(length) = &self.length {
            length.clone()
        } else if self.field_type.as_deref() == Some("variable") {
            if let Some(length_from) = &self.length_from {
                FieldLength::Variable {
                    length_from: length_from.clone(),
                }
            } else {
                FieldLength::Fixed(0)
            }
        } else {
            FieldLength::Fixed(0)
        }
    }
}

/// 解析后的字段值
#[derive(Debug, Clone)]
pub struct ParsedFieldValue {
    pub value: DecodedValue,
}

/// 解析后的通用字段集合
#[derive(Debug, Clone)]
pub struct ParsedCommonFields {
    pub fields: std::collections::HashMap<String, ParsedFieldValue>,
    pub raw_data: Vec<u8>,
}
