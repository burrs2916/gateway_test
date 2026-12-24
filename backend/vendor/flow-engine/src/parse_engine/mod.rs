//! 动态解析引擎（E3.1c 从 edge-conductor 平移，2026-12-03）。
//!
//! 「解析规则即数据」：帧识别（5 种）+ 编码（7 种）+ fieldSchema 字段表全部是运行时数据，
//! 不是代码——这正是类型包（types/）的引擎侧地基。平移时完成基座通用化手术：
//! 原 schema 解析器按字段名特判 sensorType / spraySensorType / alarmSensorType /
//! wirelessAddressRules（矿用业务渗入），实质都是「值 → 描述」查表，统一改由
//! fieldSchema 的 enum / bit_pattern / bit_field 数据表达，引擎零业务语义。
//!
//! 模块：
//! - `frame`    帧识别（header_trailer / header_length / fixed_length / delimiter / json）+ 注册表
//! - `encoding` 字段编码（uint / raw / utf8 / ascii / hex / ipv4 / mac）
//! - `field`    字段级解析
//! - `schema`   fieldSchema 驱动的对象解析器（核心）+ ParseContext
//! - `schema_types` / `schema_validator` / `encoding_types`  领域类型（随引擎同源）

pub mod encoding;
pub mod encoding_types;
pub mod field;
pub mod frame;
pub mod schema;
pub mod schema_types;
pub mod schema_validator;
pub mod traits;

pub use encoding_types::{DecodedValue, EncodingType};
pub use frame::{FrameParser, FrameParserConfig, FrameParserFactory, FrameParserRegistry, ParsedFrame};
pub use schema::SchemaParser;
pub use schema_types::{DataSchema, FieldDefinition, FieldSchema, ParseResult};
pub use traits::DataParser;

#[cfg(test)]
mod tests {
    use super::*;

    /// 通用化冒烟：enum 数据驱动的字段解析（原 sensorType 特判的等价数据表达）。
    #[test]
    fn enum_lookup_replaces_business_special_cases() {
        use schema_types::{DataSchema, FieldDefinition, FieldOffset, FieldLength};

        let field_schema = FieldSchema {
            enum_definitions: Some({
                let mut defs = std::collections::HashMap::new();
                defs.insert(
                    "sensorType".to_string(),
                    schema_types::EnumDefinition {
                        description: Some("传感器类型（类型包数据）".to_string()),
                        values: [
                            ("1".to_string(), "温度".to_string()),
                            ("2".to_string(), "湿度".to_string()),
                            ("9".to_string(), "粉尘".to_string()),
                        ]
                        .into_iter()
                        .collect(),
                    },
                );
                defs
            }),
            ..Default::default()
        };
        let parser = SchemaParser::new().with_field_schema(Some(field_schema));
        let schema = DataSchema {
            field_type: "object".to_string(),
            fields: vec![FieldDefinition {
                name: "sensorType".to_string(),
                offset: FieldOffset::Fixed(0),
                length: FieldLength::Fixed(1),
                encoding: Some("uint".to_string()),
                field_type: None,
                array_length_from: None,
                item_fields: None,
                length_prefix: None,
                bit_pattern: None,
                from_field: None,
            }],
            ..Default::default()
        };

        let result = parser.parse(&[0x01], &schema);
        assert!(result.success, "{:?}", result.error);
        // 引擎契约：enum 查表返回 {raw, description} 对象（保留原始值供下游追溯），
        // 与原版 parse_enum_value 行为一致——业务特判臂剥除后语义不变。
        assert_eq!(
            result.data.unwrap()["sensorType"],
            serde_json::json!({"raw": "1", "description": "温度"})
        );
    }
}
