use super::schema_types::{DataSchema, FieldDefinition};

#[derive(Debug, Clone)]
pub struct SchemaValidator;

impl SchemaValidator {
    pub fn new() -> Self {
        Self
    }

    pub fn validate(&self, schema: &DataSchema) -> Result<(), String> {
        match schema.field_type.as_str() {
            "empty" => Ok(()),
            "object" => self.validate_object(schema),
            "array" => self.validate_array(schema),
            _ => Err(format!("未知的 schema 类型: {}", schema.field_type)),
        }
    }

    fn validate_object(&self, schema: &DataSchema) -> Result<(), String> {
        for field in &schema.fields {
            self.validate_field(field)?;
        }
        Ok(())
    }

    fn validate_array(&self, schema: &DataSchema) -> Result<(), String> {
        if schema.array_length_from.is_none() {
            return Err("数组类型必须指定 arrayLengthFrom".to_string());
        }
        if schema.item_fields.is_none() {
            return Err("数组类型必须指定 itemFields".to_string());
        }
        Ok(())
    }

    fn validate_field(&self, field: &FieldDefinition) -> Result<(), String> {
        if field.name.is_empty() {
            return Err("字段名不能为空".to_string());
        }

        if let Some(field_type) = &field.field_type {
            if field_type == "array" {
                if field.array_length_from.is_none() {
                    return Err(format!("数组字段 {} 必须指定 arrayLengthFrom", field.name));
                }
                if field.item_fields.is_none() {
                    return Err(format!("数组字段 {} 必须指定 itemFields", field.name));
                }
            }
        }

        Ok(())
    }
}

impl Default for SchemaValidator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_empty() {
        let validator = SchemaValidator::new();
        let schema = DataSchema::default();
        assert!(validator.validate(&schema).is_ok());
    }

    #[test]
    fn test_validate_object() {
        let validator = SchemaValidator::new();
        let schema = DataSchema {
            field_type: "object".to_string(),
            fields: vec![],
            ..Default::default()
        };
        assert!(validator.validate(&schema).is_ok());
    }

    #[test]
    fn test_validate_array_missing_length_from() {
        let validator = SchemaValidator::new();
        let schema = DataSchema {
            field_type: "array".to_string(),
            array_length_from: None,
            ..Default::default()
        };
        assert!(validator.validate(&schema).is_err());
    }

    #[test]
    fn test_validate_array_missing_item_fields() {
        let validator = SchemaValidator::new();
        let schema = DataSchema {
            field_type: "array".to_string(),
            array_length_from: Some("count".to_string()),
            item_fields: None,
            ..Default::default()
        };
        assert!(validator.validate(&schema).is_err());
    }
}
