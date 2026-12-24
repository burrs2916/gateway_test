use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum FieldOffset {
    Fixed(usize),
    Variable(String),
}

impl Default for FieldOffset {
    fn default() -> Self {
        FieldOffset::Fixed(0)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum FieldLength {
    Fixed(usize),
    Variable(String),
}

impl Default for FieldLength {
    fn default() -> Self {
        FieldLength::Fixed(0)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct BitFieldValue {
    pub name: String,
    #[serde(default)]
    pub values: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct BitFieldByte {
    #[serde(flatten)]
    pub bits: HashMap<String, BitFieldValue>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct BitFieldDefinition {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub bits: Option<HashMap<String, BitFieldValue>>,
    #[serde(default)]
    pub low_byte: Option<HashMap<String, BitFieldValue>>,
    #[serde(default, rename = "lowByte")]
    pub low_byte_alt: Option<HashMap<String, BitFieldValue>>,
    #[serde(default)]
    pub high_byte: Option<HashMap<String, BitFieldValue>>,
    #[serde(default, rename = "highByte")]
    pub high_byte_alt: Option<HashMap<String, BitFieldValue>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct EnumDefinition {
    #[serde(default)]
    pub description: Option<String>,
    pub values: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct FieldSchema {
    #[serde(default)]
    pub bit_field_definitions: Option<HashMap<String, BitFieldDefinition>>,
    #[serde(default, rename = "bitFieldDefinitions")]
    pub bit_field_definitions_alt: Option<HashMap<String, BitFieldDefinition>>,
    #[serde(default)]
    pub enum_definitions: Option<HashMap<String, EnumDefinition>>,
    #[serde(default, rename = "enumDefinitions")]
    pub enum_definitions_alt: Option<HashMap<String, EnumDefinition>>,
    #[serde(default)]
    pub common_fields: Option<Vec<FieldDefinition>>,
    #[serde(default, rename = "commonFields")]
    pub common_fields_alt: Option<Vec<FieldDefinition>>,
    #[serde(default, rename = "wirelessAddressRules")]
    pub wireless_address_rules: Option<WirelessAddressRules>,
    #[serde(default, rename = "sensorTypeRules")]
    pub sensor_type_rules: Option<SensorTypeRules>,
    #[serde(default, rename = "alarmSensorTypeRules")]
    pub alarm_sensor_type_rules: Option<AlarmSensorTypeRules>,
    #[serde(default, rename = "otherDeviceTypeRules")]
    pub other_device_type_rules: Option<OtherDeviceTypeRules>,
    #[serde(default, rename = "spraySensorTypeRules")]
    pub spray_sensor_type_rules: Option<SensorTypeRules>,
    #[serde(default, rename = "mainProductCode")]
    pub main_product_code: Option<i32>,
}

impl FieldSchema {
    pub fn get_bit_field_definitions(&self) -> Option<&HashMap<String, BitFieldDefinition>> {
        self.bit_field_definitions.as_ref()
            .or(self.bit_field_definitions_alt.as_ref())
    }

    pub fn get_enum_definitions(&self) -> Option<&HashMap<String, EnumDefinition>> {
        self.enum_definitions.as_ref()
            .or(self.enum_definitions_alt.as_ref())
    }

    pub fn get_common_fields(&self) -> Option<&Vec<FieldDefinition>> {
        self.common_fields.as_ref()
            .or(self.common_fields_alt.as_ref())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct BitPatternRule {
    pub name: String,
    #[serde(default)]
    pub bit_pattern: Option<String>,
    #[serde(default, rename = "bitPattern")]
    pub bit_pattern_alt: Option<String>,
    #[serde(default, rename = "productCode")]
    pub product_code: Option<i32>,
    #[serde(default)]
    pub description: Option<String>,
}

impl BitPatternRule {
    pub fn get_bit_pattern(&self) -> Option<&str> {
        self.bit_pattern.as_deref()
            .or(self.bit_pattern_alt.as_deref())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct WirelessAddressRules {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Option<HashMap<String, BitPatternRule>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct ValueTransform {
    #[serde(default, rename = "type")]
    pub transform_type: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub threshold: Option<f64>,
    #[serde(default)]
    pub coefficient: Option<f64>,
    #[serde(default)]
    pub offset: Option<f64>,
    #[serde(default, rename = "defaultBelowThreshold")]
    pub default_below_threshold: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct SensorTypeRule {
    pub value: u8,
    pub name: String,
    #[serde(rename = "productCode")]
    pub product_code: i32,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct SensorTypeRules {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "typeField")]
    pub type_field: Option<String>,
    #[serde(default, rename = "valueTransform")]
    pub value_transform: Option<ValueTransform>,
    #[serde(default, rename = "sensorTypes")]
    pub sensor_types: Option<HashMap<String, SensorTypeRule>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct AlarmSensorTypeRule {
    #[serde(rename = "bitPosition")]
    pub bit_position: String,
    pub name: String,
    #[serde(rename = "productCode")]
    pub product_code: i32,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct AlarmSensorTypeRules {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "typeField")]
    pub type_field: Option<String>,
    #[serde(default, rename = "alarmSensorTypes")]
    pub alarm_sensor_types: Option<HashMap<String, AlarmSensorTypeRule>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct OtherDeviceTypeRule {
    pub name: String,
    #[serde(rename = "productCode")]
    pub product_code: i32,
    #[serde(default, rename = "commandCode")]
    pub command_code: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Default)]
pub struct OtherDeviceTypeRules {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Option<HashMap<String, OtherDeviceTypeRule>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct FieldDefinition {
    pub name: String,
    #[serde(default)]
    pub offset: FieldOffset,
    #[serde(default)]
    pub length: FieldLength,
    #[serde(default)]
    pub encoding: Option<String>,
    #[serde(default, rename = "type")]
    pub field_type: Option<String>,
    #[serde(default, rename = "arrayLengthFrom")]
    pub array_length_from: Option<String>,
    #[serde(default, rename = "itemFields")]
    pub item_fields: Option<Vec<FieldDefinition>>,
    #[serde(default, rename = "lengthPrefix")]
    pub length_prefix: Option<usize>,
    #[serde(default, rename = "bitPattern")]
    pub bit_pattern: Option<String>,
    #[serde(default, rename = "fromField")]
    pub from_field: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct DataSchema {
    #[serde(default = "default_schema_type", rename = "type")]
    pub field_type: String,
    #[serde(default)]
    pub fields: Vec<FieldDefinition>,
    #[serde(default, rename = "arrayLengthFrom")]
    pub array_length_from: Option<String>,
    #[serde(default)]
    pub item_fields: Option<Vec<FieldDefinition>>,
}

fn default_schema_type() -> String {
    "empty".to_string()
}

impl Default for DataSchema {
    fn default() -> Self {
        Self {
            field_type: "empty".to_string(),
            fields: Vec::new(),
            array_length_from: None,
            item_fields: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParseResult {
    pub success: bool,
    pub error: Option<String>,
    pub data: Option<serde_json::Value>,
}

impl ParseResult {
    pub fn success(data: serde_json::Value) -> Self {
        Self {
            success: true,
            error: None,
            data: Some(data),
        }
    }

    pub fn error(msg: impl Into<String>) -> Self {
        Self {
            success: false,
            error: Some(msg.into()),
            data: None,
        }
    }

    pub fn empty() -> Self {
        Self {
            success: true,
            error: None,
            data: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParseContext {
    pub values: std::collections::HashMap<String, serde_json::Value>,
    pub current_offset: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_field_offset_fixed() {
        let json = r#"0"#;
        let offset: FieldOffset = serde_json::from_str(json).unwrap();
        assert_eq!(offset, FieldOffset::Fixed(0));
    }

    #[test]
    fn test_field_offset_variable() {
        let json = r#""variable""#;
        let offset: FieldOffset = serde_json::from_str(json).unwrap();
        assert_eq!(offset, FieldOffset::Variable("variable".to_string()));
    }

    #[test]
    fn test_field_length_fixed() {
        let json = r#"1"#;
        let length: FieldLength = serde_json::from_str(json).unwrap();
        assert_eq!(length, FieldLength::Fixed(1));
    }

    #[test]
    fn test_field_length_variable() {
        let json = r#""variable""#;
        let length: FieldLength = serde_json::from_str(json).unwrap();
        assert_eq!(length, FieldLength::Variable("variable".to_string()));
    }

    #[test]
    fn test_field_definition() {
        let json = r#"{
            "name": "count",
            "offset": 0,
            "length": 1,
            "encoding": "uint"
        }"#;
        let field: FieldDefinition = serde_json::from_str(json).unwrap();
        assert_eq!(field.name, "count");
        assert_eq!(field.offset, FieldOffset::Fixed(0));
        assert_eq!(field.length, FieldLength::Fixed(1));
        assert_eq!(field.encoding, Some("uint".to_string()));
    }

    #[test]
    fn test_data_schema_object() {
        let json = r#"{
            "type": "object",
            "fields": [
                {
                    "name": "count",
                    "offset": 0,
                    "length": 1,
                    "encoding": "uint"
                }
            ]
        }"#;
        let schema: DataSchema = serde_json::from_str(json).unwrap();
        assert_eq!(schema.field_type, "object");
        assert_eq!(schema.fields.len(), 1);
    }

    #[test]
    fn test_data_schema_array() {
        let json = r#"{
            "type": "object",
            "fields": [
                {
                    "name": "count",
                    "offset": 0,
                    "length": 1,
                    "encoding": "uint"
                },
                {
                    "name": "items",
                    "type": "array",
                    "arrayLengthFrom": "count",
                    "itemFields": [
                        {
                            "name": "id",
                            "offset": 0,
                            "length": 1,
                            "encoding": "uint"
                        }
                    ]
                }
            ]
        }"#;
        let schema: DataSchema = serde_json::from_str(json).unwrap();
        assert_eq!(schema.fields.len(), 2);
        
        let items_field = &schema.fields[1];
        assert_eq!(items_field.field_type, Some("array".to_string()));
        assert_eq!(items_field.array_length_from, Some("count".to_string()));
        assert!(items_field.item_fields.is_some());
    }
}
