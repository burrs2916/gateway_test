use crate::parse_engine::schema_types::{
    BitFieldDefinition, DataSchema, EnumDefinition, FieldDefinition, FieldOffset, FieldLength,
    ParseResult, FieldSchema,
};
use crate::parse_engine::encoding_types::{EncodingType, DecodedValue};
use crate::parse_engine::traits::DataParser;
use super::context::ParseContext;
use serde_json::Value;

pub struct SchemaParser {
    field_schema: Option<FieldSchema>,
}

impl SchemaParser {
    pub fn new() -> Self {
        Self { field_schema: None }
    }

    pub fn with_field_schema(mut self, field_schema: Option<FieldSchema>) -> Self {
        self.field_schema = field_schema;
        self
    }

    fn parse_object(&self, data: &[u8], schema: &DataSchema) -> ParseResult {
        let mut result = serde_json::Map::new();
        let mut context = ParseContext::new().with_field_schema(self.field_schema.clone());

        for field in &schema.fields {
            match self.parse_field(data, field, &context) {
                Ok((name, value, bytes_consumed)) => {
                    result.insert(name.clone(), value.clone());
                    context = context.with_value(name, value);
                    context.advance(bytes_consumed);
                }
                Err(e) => {
                    return ParseResult::error(e);
                }
            }
        }

        ParseResult::success(serde_json::Value::Object(result))
    }

    fn parse_field(
        &self,
        data: &[u8],
        field: &FieldDefinition,
        context: &ParseContext,
    ) -> Result<(String, serde_json::Value, usize), String> {
        if let Some(from_field) = &field.from_field {
            if let Some(source_value) = context.get_value(from_field) {
                let value_str = match source_value {
                    Value::String(s) => s.clone(),
                    Value::Object(obj) => {
                        if let Some(raw) = obj.get("raw") {
                            match raw {
                                Value::String(s) => s.clone(),
                                _ => source_value.to_string(),
                            }
                        } else {
                            source_value.to_string()
                        }
                    }
                    _ => source_value.to_string(),
                };
                
                let final_value = if field.bit_pattern.is_some() {
                    self.parse_bit_pattern(&value_str, field, context)?
                } else {
                    source_value.clone()
                };
                
                return Ok((field.name.clone(), final_value, 0));
            }
        }

        let offset = match &field.offset {
            FieldOffset::Fixed(o) => {
                if let Some(field_type) = &field.field_type {
                    if field_type == "array" && *o == 0 && context.current_offset > 0 {
                        context.current_offset
                    } else {
                        *o
                    }
                } else {
                    *o
                }
            }
            FieldOffset::Variable(_) => context.current_offset,
        };

        if offset >= data.len() {
            return Ok((field.name.clone(), serde_json::Value::Null, 0));
        }

        if let Some(field_type) = &field.field_type {
            if field_type == "array" {
                return self.parse_array_field(data, field, context, offset);
            }
        }

        let (field_length, prefix_bytes) = if let Some(prefix_size) = field.length_prefix {
            if offset + prefix_size > data.len() {
                return Ok((field.name.clone(), serde_json::Value::Null, 0));
            }
            let prefix_data = &data[offset..offset + prefix_size];
            let content_length = match prefix_size {
                1 => prefix_data[0] as usize,
                2 => u16::from_be_bytes([prefix_data[0], prefix_data[1]]) as usize,
                4 => u32::from_be_bytes([prefix_data[0], prefix_data[1], prefix_data[2], prefix_data[3]]) as usize,
                _ => return Err(format!("不支持的长度前缀大小: {}", prefix_size)),
            };
            (content_length, prefix_size)
        } else {
            match &field.length {
                FieldLength::Fixed(l) => (*l, 0),
                FieldLength::Variable(key) => {
                    (context.get_u64(key).unwrap_or(0) as usize, 0)
                }
            }
        };

        let data_start = offset + prefix_bytes;
        let end = std::cmp::min(data_start + field_length, data.len());
        let field_data = &data[data_start..end];

        let decoded_value = self.decode_field(field_data, field, field_length)?;

        let final_value = if let Some(bit_field_def) = context.get_bit_field_definition(&field.name) {
            self.parse_bit_field(field_data, bit_field_def)?
        } else if let Some(encoding) = &field.encoding {
            // 基座通用化（E3.1c）：原引擎按字段名特判 sensorType/spraySensorType/alarmSensorType
            // （矿用业务渗入）。三者的实质都是「值 → 描述」查表，统一由 fieldSchema 的
            // enum / bit_pattern 数据表达——业务规则进类型包，解析引擎零业务语义。
            match encoding.as_str() {
                _ => {
                    if let Some(enum_def) = context.get_enum_definition(&field.name) {
                        self.parse_enum_value(&decoded_value.display, enum_def)?
                    } else if field.bit_pattern.is_some() || field.from_field.is_some() {
                        self.parse_bit_pattern(&decoded_value.display, field, context)?
                    } else {
                        Value::String(decoded_value.display.clone())
                    }
                }
            }
        } else if let Some(enum_def) = context.get_enum_definition(&field.name) {
            self.parse_enum_value(&decoded_value.display, enum_def)?
        } else if field.bit_pattern.is_some() || field.from_field.is_some() {
            self.parse_bit_pattern(&decoded_value.display, field, context)?
        } else {
            Value::String(decoded_value.display.clone())
        };

        let total_bytes = prefix_bytes + field_length;
        Ok((field.name.clone(), final_value, total_bytes))
    }

    fn parse_bit_pattern(
        &self,
        value_str: &str,
        field: &FieldDefinition,
        context: &ParseContext,
    ) -> Result<Value, String> {
        let value = value_str.parse::<u8>().unwrap_or(0);
        
        tracing::debug!("🔍 parse_bit_pattern: value={}, field_name={}, bit_pattern={:?}", 
            value, field.name, field.bit_pattern);
        
        let Some(pattern) = field.bit_pattern.as_deref() else {
            return Ok(Value::String(value.to_string()));
        };
        if self.matches_bit_pattern(value, pattern) {
            let mut result = serde_json::Map::new();
            result.insert("raw".to_string(), Value::String(value.to_string()));
            if let Some(enum_def) = context.get_enum_definition(&field.name) {
                return self.parse_enum_value(&value.to_string(), enum_def);
            }
            result.insert("description".to_string(), Value::String(pattern.to_string()));
            return Ok(Value::Object(result));
        }
        Ok(Value::String(value.to_string()))
    }

    fn matches_bit_pattern(&self, value: u8, pattern: &str) -> bool {
        if pattern.len() != 8 {
            return false;
        }
        
        let pattern_bytes = pattern.as_bytes();
        for (i, &c) in pattern_bytes.iter().enumerate() {
            let bit_pos = 7 - i;
            let bit_val = (value >> bit_pos) & 1;
            
            match c {
                b'0' => {
                    if bit_val != 0 {
                        return false;
                    }
                }
                b'1' => {
                    if bit_val != 1 {
                        return false;
                    }
                }
                b'x' | b'X' => {
                    continue;
                }
                _ => {
                    continue;
                }
            }
        }
        true
    }

    fn parse_bit_field(&self, data: &[u8], definition: &BitFieldDefinition) -> Result<Value, String> {
        if data.is_empty() {
            return Ok(Value::Null);
        }

        let mut result = serde_json::Map::new();
        let raw_hex = data.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" ");
        result.insert("raw".to_string(), Value::String(raw_hex));

        let mut parsed = serde_json::Map::new();

        if let Some(bits) = &definition.bits {
            if data.len() >= 1 {
                let byte_val = data[0];
                for (bit_str, bit_def) in bits {
                    if let Ok(bit_num) = bit_str.parse::<u8>() {
                        if bit_num < 8 {
                            let is_set = (byte_val >> bit_num) & 1 == 1;
                            if !bit_def.values.is_empty() {
                                let value_key = if is_set { "1" } else { "0" };
                                let display = bit_def.values.get(value_key)
                                    .map(|s| s.as_str())
                                    .unwrap_or(if is_set { "是" } else { "否" });
                                parsed.insert(bit_def.name.clone(), Value::String(display.to_string()));
                            } else {
                                parsed.insert(bit_def.name.clone(), Value::Bool(is_set));
                            }
                        }
                    } else if bit_str.contains('-') {
                        let parts: Vec<&str> = bit_str.split('-').collect();
                        if parts.len() == 2 {
                            if let (Ok(start), Ok(end)) = (parts[0].parse::<u8>(), parts[1].parse::<u8>()) {
                                let mut reserved_bits = serde_json::Map::new();
                                for b in start..=end {
                                    let is_set = (byte_val >> b) & 1 == 1;
                                    reserved_bits.insert(format!("bit{}", b), Value::Bool(is_set));
                                }
                                parsed.insert(bit_def.name.clone(), Value::Object(reserved_bits));
                            }
                        }
                    }
                }
            }
        }

        if let Some(low_byte) = definition.low_byte.as_ref().or(definition.low_byte_alt.as_ref()) {
            if data.len() >= 2 {
                let byte_val = data[1];
                for (bit_str, bit_def) in low_byte {
                    if let Ok(bit_num) = bit_str.parse::<u8>() {
                        if bit_num < 8 {
                            let is_set = (byte_val >> bit_num) & 1 == 1;
                            if !bit_def.values.is_empty() {
                                let value_key = if is_set { "1" } else { "0" };
                                let display = bit_def.values.get(value_key)
                                    .map(|s| s.as_str())
                                    .unwrap_or(if is_set { "是" } else { "否" });
                                parsed.insert(bit_def.name.clone(), Value::String(display.to_string()));
                            } else {
                                parsed.insert(bit_def.name.clone(), Value::Bool(is_set));
                            }
                        }
                    } else if bit_str.contains('-') {
                        let parts: Vec<&str> = bit_str.split('-').collect();
                        if parts.len() == 2 {
                            if let (Ok(start), Ok(end)) = (parts[0].parse::<u8>(), parts[1].parse::<u8>()) {
                                let mut reserved_bits = serde_json::Map::new();
                                for b in start..=end {
                                    let is_set = (byte_val >> b) & 1 == 1;
                                    reserved_bits.insert(format!("bit{}", b), Value::Bool(is_set));
                                }
                                parsed.insert(bit_def.name.clone(), Value::Object(reserved_bits));
                            }
                        }
                    }
                }
            }
        }

        if let Some(high_byte) = definition.high_byte.as_ref().or(definition.high_byte_alt.as_ref()) {
            if data.len() >= 1 {
                let byte_val = data[0];
                for (bit_str, bit_def) in high_byte {
                    if let Ok(bit_num) = bit_str.parse::<u8>() {
                        if bit_num < 8 {
                            let is_set = (byte_val >> bit_num) & 1 == 1;
                            if !bit_def.values.is_empty() {
                                let value_key = if is_set { "1" } else { "0" };
                                let display = bit_def.values.get(value_key)
                                    .map(|s| s.as_str())
                                    .unwrap_or(if is_set { "是" } else { "否" });
                                parsed.insert(bit_def.name.clone(), Value::String(display.to_string()));
                            } else {
                                parsed.insert(bit_def.name.clone(), Value::Bool(is_set));
                            }
                        }
                    } else if bit_str.contains('-') {
                        let parts: Vec<&str> = bit_str.split('-').collect();
                        if parts.len() == 2 {
                            if let (Ok(start), Ok(end)) = (parts[0].parse::<u8>(), parts[1].parse::<u8>()) {
                                let mut reserved_bits = serde_json::Map::new();
                                for b in start..=end {
                                    let is_set = (byte_val >> b) & 1 == 1;
                                    reserved_bits.insert(format!("bit{}", b), Value::Bool(is_set));
                                }
                                parsed.insert(bit_def.name.clone(), Value::Object(reserved_bits));
                            }
                        }
                    }
                }
            }
        }

        result.insert("parsed".to_string(), Value::Object(parsed));
        Ok(Value::Object(result))
    }

    fn parse_enum_value(&self, raw_value: &str, definition: &EnumDefinition) -> Result<Value, String> {
        let mut result = serde_json::Map::new();
        result.insert("raw".to_string(), Value::String(raw_value.to_string()));

        if let Some(description) = definition.values.get(raw_value) {
            result.insert("description".to_string(), Value::String(description.clone()));
        } else {
            result.insert("description".to_string(), Value::String("未知".to_string()));
        }

        Ok(Value::Object(result))
    }

    fn parse_array_field(
        &self,
        data: &[u8],
        field: &FieldDefinition,
        context: &ParseContext,
        start_offset: usize,
    ) -> Result<(String, serde_json::Value, usize), String> {
        let length_key = field.array_length_from.as_ref()
            .ok_or_else(|| format!("数组字段 {} 缺少 arrayLengthFrom", field.name))?;

        let array_length = context.get_u64(length_key).unwrap_or(0) as usize;

        let item_fields = field.item_fields.as_ref()
            .ok_or_else(|| format!("数组字段 {} 缺少 itemFields", field.name))?;

        let mut items = Vec::new();
        let mut current_offset = start_offset;

        for _ in 0..array_length {
            if current_offset >= data.len() {
                break;
            }

            let mut item_map = serde_json::Map::new();
            let mut item_context = ParseContext::new()
                .with_offset(current_offset - start_offset)
                .with_field_schema(self.field_schema.clone());
            let mut item_total_bytes = 0usize;

            for item_field in item_fields {
                let field_offset = match &item_field.offset {
                    FieldOffset::Fixed(o) => {
                        // 修复：嵌套数组字段如果 offset=0 且前面已有字段被解析(item_total_bytes > 0)，
                        // 应从已解析字段的末尾开始，而不是从 item 起始位置开始。
                        // 与 parse_field 中的逻辑保持一致。
                        if let Some(field_type) = &item_field.field_type {
                            if field_type == "array" && *o == 0 && item_total_bytes > 0 {
                                current_offset + item_total_bytes
                            } else {
                                current_offset + *o
                            }
                        } else {
                            current_offset + *o
                        }
                    }
                    FieldOffset::Variable(key) => {
                        let base = item_context.get_u64(key).unwrap_or(0) as usize;
                        current_offset + base
                    }
                };

                if field_offset >= data.len() {
                    break;
                }

                if let Some(field_type) = &item_field.field_type {
                    if field_type == "array" {
                        let (name, nested_array_value, nested_bytes) = self.parse_array_field(
                            data,
                            item_field,
                            &item_context,
                            field_offset,
                        )?;
                        
                        if field_offset - current_offset + nested_bytes > item_total_bytes {
                            item_total_bytes = field_offset - current_offset + nested_bytes;
                        }
                        
                        item_map.insert(name.clone(), nested_array_value.clone());
                        item_context = item_context.with_value(name, nested_array_value);
                        continue;
                    }
                }

                let (field_length, prefix_bytes) = if let Some(prefix_size) = item_field.length_prefix {
                    if field_offset + prefix_size > data.len() {
                        break;
                    }
                    let prefix_data = &data[field_offset..field_offset + prefix_size];
                    let content_length = match prefix_size {
                        1 => prefix_data[0] as usize,
                        2 => u16::from_be_bytes([prefix_data[0], prefix_data[1]]) as usize,
                        4 => u32::from_be_bytes([prefix_data[0], prefix_data[1], prefix_data[2], prefix_data[3]]) as usize,
                        _ => return Err(format!("不支持的长度前缀大小: {}", prefix_size)),
                    };
                    (content_length, prefix_size)
                } else {
                    match &item_field.length {
                        FieldLength::Fixed(l) => (*l, 0),
                        FieldLength::Variable(key) => {
                            (item_context.get_u64(key).unwrap_or(0) as usize, 0)
                        }
                    }
                };

                let final_value = if let Some(from_field) = &item_field.from_field {
                    tracing::debug!("🔍 检测到 fromField: field_name={}, from_field={}", item_field.name, from_field);
                    if let Some(source_value) = item_context.get_value(from_field) {
                        tracing::debug!("✅ 找到源字段值: from_field={}, source_value={:?}", from_field, source_value);
                        let value_str = match source_value {
                            Value::String(s) => s.clone(),
                            Value::Object(obj) => {
                                if let Some(raw) = obj.get("raw") {
                                    match raw {
                                        Value::String(s) => s.clone(),
                                        _ => source_value.to_string(),
                                    }
                                } else {
                                    source_value.to_string()
                                }
                            }
                            _ => source_value.to_string(),
                        };
                        
                        tracing::debug!("🔍 检查 bitPattern: field_name={}, bit_pattern={:?}", item_field.name, item_field.bit_pattern);
                        if item_field.bit_pattern.is_some() {
                            tracing::debug!("✅ 调用 parse_bit_pattern: value_str={}, field_name={}", value_str, item_field.name);
                            self.parse_bit_pattern(&value_str, item_field, &item_context)?
                        } else {
                            tracing::debug!("⚠️ 没有 bitPattern，直接返回源值");
                            source_value.clone()
                        }
                    } else {
                        tracing::debug!("⚠️ 未找到源字段值: from_field={}", from_field);
                        Value::Null
                    }
                } else {
                    let data_start = field_offset + prefix_bytes;
                    let end = std::cmp::min(data_start + field_length, data.len());
                    let field_data = &data[data_start..end];

                    let decoded_value = self.decode_field(field_data, item_field, field_length)?;

                    if let Some(bit_field_def) = item_context.get_bit_field_definition(&item_field.name) {
                        self.parse_bit_field(field_data, bit_field_def)?
                    } else if let Some(encoding) = &item_field.encoding {
                        match encoding.as_str() {
                            // 数组字段同款通用化（E3.1c）：无业务特判。
                            _ => {
                                if let Some(enum_def) = item_context.get_enum_definition(&item_field.name) {
                                    self.parse_enum_value(&decoded_value.display, enum_def)?
                                } else {
                                    Value::String(decoded_value.display.clone())
                                }
                            }
                        }
                    } else if let Some(enum_def) = item_context.get_enum_definition(&item_field.name) {
                        self.parse_enum_value(&decoded_value.display, enum_def)?
                    } else {
                        Value::String(decoded_value.display.clone())
                    }
                };

                let total_field_bytes = prefix_bytes + field_length;
                if field_offset - current_offset + total_field_bytes > item_total_bytes {
                    item_total_bytes = field_offset - current_offset + total_field_bytes;
                }

                item_map.insert(item_field.name.clone(), final_value.clone());
                item_context = item_context.with_value(item_field.name.clone(), final_value);
            }

            current_offset += item_total_bytes;
            items.push(serde_json::Value::Object(item_map));
        }

        let total_bytes = current_offset - start_offset;
        Ok((field.name.clone(), serde_json::Value::Array(items), total_bytes))
    }

    fn decode_field(&self, data: &[u8], field: &FieldDefinition, length: usize) -> Result<DecodedValue, String> {
        let encoding_str = field.encoding.as_deref().unwrap_or("raw");
        let encoding_type = EncodingType::from_str(encoding_str)
            .unwrap_or(EncodingType::Raw);

        match encoding_type {
            EncodingType::Uint => self.decode_uint(data, length),
            EncodingType::Raw => Ok(DecodedValue::new(
                data.to_vec(),
                data.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" "),
            )),
            EncodingType::Utf8 => Ok(DecodedValue::new(
                data.to_vec(),
                String::from_utf8_lossy(data).to_string(),
            )),
            EncodingType::Hex => Ok(DecodedValue::new(
                data.to_vec(),
                data.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(""),
            )),
            EncodingType::Ascii => Ok(DecodedValue::new(
                data.to_vec(),
                data.iter()
                    .map(|&b| if b >= 0x20 && b <= 0x7E { b as char } else { '.' })
                    .collect(),
            )),
            EncodingType::Ipv4 => self.decode_ipv4(data),
            EncodingType::Mac => self.decode_mac(data),
        }
    }

    fn decode_uint(&self, data: &[u8], length: usize) -> Result<DecodedValue, String> {
        let value = match length {
            1 => data.first().copied().unwrap_or(0) as u64,
            2 => u16::from_be_bytes([data.get(0).copied().unwrap_or(0), data.get(1).copied().unwrap_or(0)]) as u64,
            4 => u32::from_be_bytes([
                data.get(0).copied().unwrap_or(0),
                data.get(1).copied().unwrap_or(0),
                data.get(2).copied().unwrap_or(0),
                data.get(3).copied().unwrap_or(0),
            ]) as u64,
            8 => u64::from_be_bytes([
                data.get(0).copied().unwrap_or(0),
                data.get(1).copied().unwrap_or(0),
                data.get(2).copied().unwrap_or(0),
                data.get(3).copied().unwrap_or(0),
                data.get(4).copied().unwrap_or(0),
                data.get(5).copied().unwrap_or(0),
                data.get(6).copied().unwrap_or(0),
                data.get(7).copied().unwrap_or(0),
            ]),
            _ => return Err(format!("不支持的整数长度: {}", length)),
        };
        Ok(DecodedValue::new(data.to_vec(), value.to_string()))
    }

    fn decode_ipv4(&self, data: &[u8]) -> Result<DecodedValue, String> {
        if data.len() < 4 {
            return Err("IPv4 地址需要 4 字节".to_string());
        }
        let ip = format!("{}.{}.{}.{}", data[0], data[1], data[2], data[3]);
        Ok(DecodedValue::new(data[..4].to_vec(), ip))
    }

    fn decode_mac(&self, data: &[u8]) -> Result<DecodedValue, String> {
        if data.len() < 6 {
            return Err("MAC 地址需要 6 字节".to_string());
        }
        let mac = data[..6].iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(":");
        Ok(DecodedValue::new(data[..6].to_vec(), mac))
    }
}

impl DataParser for SchemaParser {
    fn parse(&self, data: &[u8], schema: &DataSchema) -> ParseResult {
        match schema.field_type.as_str() {
            "empty" => ParseResult::empty(),
            "object" => self.parse_object(data, schema),
            "array" => {
                let length = schema.array_length_from.as_ref()
                    .and_then(|key| {
                        None
                    })
                    .unwrap_or(0);

                let item_fields = match &schema.item_fields {
                    Some(fields) => fields,
                    None => return ParseResult::error("数组缺少 itemFields 定义"),
                };

                let mut items = Vec::new();
                let mut offset = 0usize;

                for _ in 0..length {
                    if offset >= data.len() {
                        break;
                    }

                    let item_schema = DataSchema {
                        field_type: "object".to_string(),
                        fields: item_fields.clone(),
                        array_length_from: None,
                        item_fields: None,
                    };

                    match self.parse_object(&data[offset..], &item_schema) {
                        ParseResult { success: true, data: Some(item), .. } => {
                            if let Some(size) = self.calculate_item_size(&item, item_fields) {
                                offset += size;
                            }
                            items.push(item);
                        }
                        _ => break,
                    }
                }

                ParseResult::success(serde_json::Value::Array(items))
            }
            _ => ParseResult::error(format!("未知的 schema 类型: {}", schema.field_type)),
        }
    }

    fn name(&self) -> &str {
        "SchemaParser"
    }
}

impl SchemaParser {
    fn calculate_item_size(&self, item: &serde_json::Value, fields: &[FieldDefinition]) -> Option<usize> {
        let obj = item.as_object()?;
        let mut total = 0usize;

        for field in fields {
            let length = match &field.length {
                FieldLength::Fixed(l) => *l,
                FieldLength::Variable(_) => {
                    obj.get(&field.name)
                        .and_then(|v| v.as_str())
                        .map(|s| s.len())
                        .unwrap_or(0)
                }
            };
            total += length;
        }

        Some(total)
    }
}

impl Default for SchemaParser {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_engine::schema_types::BitFieldValue;

    #[test]
    fn test_parse_empty() {
        let parser = SchemaParser::new();
        let schema = DataSchema::default();
        let result = parser.parse(&[], &schema);
        assert!(result.success);
        assert!(result.data.is_none());
    }

    #[test]
    fn test_parse_simple_object() {
        let parser = SchemaParser::new();
        let schema = DataSchema {
            field_type: "object".to_string(),
            fields: vec![
                FieldDefinition {
                    name: "count".to_string(),
                    offset: FieldOffset::Fixed(0),
                    length: FieldLength::Fixed(1),
                    encoding: Some("uint".to_string()),
                    field_type: None,
                    array_length_from: None,
                    item_fields: None,
                    length_prefix: None,
                    bit_pattern: None,
                    from_field: None,
                },
            ],
            ..Default::default()
        };

        let data = [0x02];
        let result = parser.parse(&data, &schema);
        assert!(result.success);

        let binding = result.data.unwrap();
        let obj = binding.as_object().unwrap();
        assert_eq!(obj.get("count").unwrap().as_str().unwrap(), "2");
    }

    #[test]
    fn test_parse_bit_field() {
        let field_schema = FieldSchema {
            bit_field_definitions_alt: Some({
                let mut defs = std::collections::HashMap::new();
                defs.insert("alarmSensorInfo".to_string(), BitFieldDefinition {
                    description: Some("报警传感器信息（2字节）".to_string()),
                    bits: None,
                    low_byte: None,
                    low_byte_alt: Some({
                        let mut low = std::collections::HashMap::new();
                        low.insert("0".to_string(), BitFieldValue {
                            name: "割煤机位置".to_string(),
                            values: [("0".to_string(), "无".to_string()), ("1".to_string(), "有".to_string())].into_iter().collect(),
                        });
                        low.insert("1".to_string(), BitFieldValue {
                            name: "移架".to_string(),
                            values: [("0".to_string(), "无".to_string()), ("1".to_string(), "有".to_string())].into_iter().collect(),
                        });
                        low
                    }),
                    high_byte: None,
                    high_byte_alt: None,
                });
                defs
            }),
            ..Default::default()
        };

        let parser = SchemaParser::new().with_field_schema(Some(field_schema));
        
        let schema = DataSchema {
            field_type: "object".to_string(),
            fields: vec![
                FieldDefinition {
                    name: "alarmSensorInfo".to_string(),
                    offset: FieldOffset::Fixed(0),
                    length: FieldLength::Fixed(2),
                    encoding: Some("raw".to_string()),
                    field_type: None,
                    array_length_from: None,
                    item_fields: None,
                    length_prefix: None,
                    bit_pattern: None,
                    from_field: None,
                },
            ],
            ..Default::default()
        };

        let data = [0x00, 0x03];
        let result = parser.parse(&data, &schema);
        assert!(result.success);

        let binding = result.data.unwrap();
        let obj = binding.as_object().unwrap();
        let alarm_sensor = obj.get("alarmSensorInfo").unwrap().as_object().unwrap();
        
        assert!(alarm_sensor.contains_key("raw"));
        assert!(alarm_sensor.contains_key("parsed"));
        
        let parsed = alarm_sensor.get("parsed").unwrap().as_object().unwrap();
        assert_eq!(parsed.get("割煤机位置").unwrap().as_str().unwrap(), "有");
        assert_eq!(parsed.get("移架").unwrap().as_str().unwrap(), "有");
    }

    #[test]
    fn test_parse_enum() {
        let field_schema = FieldSchema {
            enum_definitions_alt: Some({
                let mut defs = std::collections::HashMap::new();
                defs.insert("scene".to_string(), EnumDefinition {
                    description: Some("场景".to_string()),
                    values: [("0".to_string(), "综采".to_string()), ("1".to_string(), "掘进".to_string())].into_iter().collect(),
                });
                defs
            }),
            ..Default::default()
        };

        let parser = SchemaParser::new().with_field_schema(Some(field_schema));
        
        let schema = DataSchema {
            field_type: "object".to_string(),
            fields: vec![
                FieldDefinition {
                    name: "scene".to_string(),
                    offset: FieldOffset::Fixed(0),
                    length: FieldLength::Fixed(1),
                    encoding: Some("uint".to_string()),
                    field_type: None,
                    array_length_from: None,
                    item_fields: None,
                    length_prefix: None,
                    bit_pattern: None,
                    from_field: None,
                },
            ],
            ..Default::default()
        };

        let data = [0x00];
        let result = parser.parse(&data, &schema);
        assert!(result.success);

        let binding = result.data.unwrap();
        let obj = binding.as_object().unwrap();
        let scene = obj.get("scene").unwrap().as_object().unwrap();
        
        assert_eq!(scene.get("raw").unwrap().as_str().unwrap(), "0");
        assert_eq!(scene.get("description").unwrap().as_str().unwrap(), "综采");
    }

    /// 端到端测试：模拟 0x061e 的频率传感器解析
    /// 验证嵌套数组 frequencySensors 的偏移是否正确
    #[test]
    fn test_parse_nested_arrays_with_enum_lookup() {
        // 通用化改造（E3.1c）：原 test_parse_061e 依赖矿用业务特判 sensorTypeRules
        // （valueTransform 线性变换 + productCode 查表）。基座引擎零业务语义，
        // 同等「类型 → 描述」行为由 enumDefinitions 数据表达；嵌套数组 +
        // arrayLengthFrom + lengthPrefix + variable offset 的结构能力保持覆盖。
        let field_schema_json = r#"{
            "enumDefinitions": {
                "sensorType": {
                    "description": "传感器类型（类型包数据）",
                    "values": {
                        "0": "风速传感器", "1": "风压传感器", "2": "CH4传感器",
                        "3": "CO传感器", "4": "温度传感器", "5": "粉尘传感器"
                    }
                }
            }
        }"#;
        let field_schema: FieldSchema = serde_json::from_str(field_schema_json).unwrap();

        // 构造 0x061e 的 schema（模拟实际配置）
        let schema_json = r#"{
            "type": "object",
            "fields": [
                {"name": "motionDirection", "length": 1, "offset": 0, "encoding": "uint"},
                {"name": "coalPosition", "length": 1, "offset": 1, "encoding": "uint"},
                {"name": "coalPositionDisplay", "length": "variable", "offset": 2, "encoding": "utf8", "lengthPrefix": 2},
                {"name": "controllerCount", "length": 1, "offset": "variable", "encoding": "uint"},
                {
                    "name": "controllers",
                    "type": "array",
                    "arrayLengthFrom": "controllerCount",
                    "itemFields": [
                        {"name": "controllerId", "length": 1, "offset": 0, "encoding": "uint"},
                        {"name": "controllerState", "length": 1, "offset": 1, "encoding": "raw"},
                        {"name": "batteryWarning", "length": 2, "offset": 2, "encoding": "raw"},
                        {"name": "alarmSensors", "length": 2, "offset": 4, "encoding": "raw"},
                        {"name": "frequencySensorCount", "length": 1, "offset": 6, "encoding": "uint"},
                        {
                            "name": "frequencySensors",
                            "type": "array",
                            "arrayLengthFrom": "frequencySensorCount",
                            "itemFields": [
                                {"name": "sensorType", "length": 1, "offset": 0, "encoding": "uint"},
                                {"name": "sensorValue", "length": 2, "offset": 1, "encoding": "uint"}
                            ]
                        }
                    ]
                }
            ]
        }"#;
        let schema: DataSchema = serde_json::from_str(schema_json).unwrap();

        // 构造模拟数据：
        // motionDirection=0x01, coalPosition=0x02
        // coalPositionDisplay 长度=0x0000（空字符串）
        // controllerCount=1
        // controller:
        //   controllerId=0x03 (分控器ID=3)
        //   controllerState=0x00
        //   batteryWarning=0x0000
        //   alarmSensors=0x0000
        //   frequencySensorCount=1
        //   frequencySensor[0]:
        //     sensorType=0x05 (粉尘, productCode=18015)
        //     sensorValue=0x012C (300)
        let data: Vec<u8> = vec![
            0x01,       // motionDirection
            0x02,       // coalPosition
            0x00, 0x00, // coalPositionDisplay length=0
            0x01,       // controllerCount=1
            // controller 0:
            0x03,       // controllerId=3
            0x00,       // controllerState
            0x00, 0x00, // batteryWarning
            0x00, 0x00, // alarmSensors
            0x01,       // frequencySensorCount=1
            // frequencySensor[0]:
            0x05,       // sensorType=5 (粉尘)
            0x01, 0x2C, // sensorValue=300
        ];

        let parser = SchemaParser::new().with_field_schema(Some(field_schema));
        let result = parser.parse(&data, &schema);
        
        assert!(result.success, "解析应成功: {:?}", result.error);
        
        let parsed = result.data.as_ref().unwrap();
        println!("📊 解析结果: {}", serde_json::to_string_pretty(parsed).unwrap());

        // 验证 controllers 数组
        let controllers = parsed.get("controllers").unwrap().as_array().unwrap();
        assert_eq!(controllers.len(), 1, "应有1个分控器");

        let controller = &controllers[0];
        
        // 验证 controllerId
        let controller_id = controller.get("controllerId").unwrap();
        println!("📋 controllerId: {:?}", controller_id);
        
        // 验证 frequencySensorCount
        let freq_count = controller.get("frequencySensorCount").unwrap();
        println!("📋 frequencySensorCount: {:?}", freq_count);
        
        // 验证 frequencySensors
        let freq_sensors = controller.get("frequencySensors").unwrap().as_array().unwrap();
        assert_eq!(freq_sensors.len(), 1, "应有1个频率传感器");
        
        let sensor = &freq_sensors[0];
        println!("📋 frequencySensor[0]: {}", serde_json::to_string_pretty(sensor).unwrap());
        
        // 关键验证：sensorType 走 enum 数据查表（原业务 productCode 特判的等价表达），
        // 引擎契约返回 {raw, description} 对象。
        let sensor_type = sensor.get("sensorType").unwrap().as_object().unwrap();
        let raw = sensor_type.get("raw").unwrap().as_str().unwrap();
        let description = sensor_type.get("description").unwrap().as_str().unwrap();

        println!("📋 sensorType.raw: {}", raw);
        println!("📋 sensorType.description: {}", description);

        assert_eq!(raw, "5", "sensorType.raw 应为原始值 5, 实际得到: {}", raw);
        assert_eq!(description, "粉尘传感器", "description 应为'粉尘传感器'");

        // sensorValue 不再经过业务 valueTransform 线性变换，保持原始采集值 300。
        // （量程换算属流程引擎 ScaleExec 变换节点的职责，解析引擎只负责解码。）
        let sensor_value = sensor.get("sensorValue").unwrap().as_str().unwrap();
        assert_eq!(sensor_value, "300", "sensorValue 应为原始值 300, 实际得到: {}", sensor_value);
    }
}
