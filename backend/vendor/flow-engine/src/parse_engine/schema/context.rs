use std::collections::HashMap;
use serde_json::Value;
use crate::parse_engine::schema_types::{BitFieldDefinition, EnumDefinition, FieldSchema};

#[derive(Debug, Clone, Default)]
pub struct ParseContext {
    pub values: HashMap<String, Value>,
    pub current_offset: usize,
    pub field_schema: Option<FieldSchema>,
}

impl ParseContext {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_value(mut self, key: String, value: Value) -> Self {
        self.values.insert(key, value);
        self
    }

    pub fn with_offset(mut self, offset: usize) -> Self {
        self.current_offset = offset;
        self
    }

    pub fn with_field_schema(mut self, field_schema: Option<FieldSchema>) -> Self {
        self.field_schema = field_schema;
        self
    }

    pub fn get_value(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    pub fn get_u64(&self, key: &str) -> Option<u64> {
        self.values.get(key).and_then(|v| {
            match v {
                Value::Number(n) => n.as_u64(),
                Value::String(s) => s.parse::<u64>().ok(),
                _ => None,
            }
        })
    }

    pub fn advance(&mut self, bytes: usize) {
        self.current_offset += bytes;
    }

    pub fn get_bit_field_definition(&self, name: &str) -> Option<&BitFieldDefinition> {
        self.field_schema.as_ref()
            .and_then(|fs| fs.get_bit_field_definitions())
            .and_then(|defs| defs.get(name))
    }

    pub fn get_enum_definition(&self, name: &str) -> Option<&EnumDefinition> {
        self.field_schema.as_ref()
            .and_then(|fs| fs.get_enum_definitions())
            .and_then(|defs| defs.get(name))
    }
}
