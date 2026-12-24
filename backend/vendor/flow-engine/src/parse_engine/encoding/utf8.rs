//! UTF-8 编码解码器

use super::{EncodingDecoder, EncodingType, DecodedValue};

pub struct Utf8Decoder;

impl Utf8Decoder {
    pub fn new() -> Self {
        Self
    }
}

impl EncodingDecoder for Utf8Decoder {
    fn decode(&self, data: &[u8], length: usize) -> Result<DecodedValue, String> {
        if data.is_empty() {
            return Ok(DecodedValue::new(vec![], String::new()));
        }
        
        let bytes_to_read = std::cmp::min(length, data.len());
        let raw = data[..bytes_to_read].to_vec();
        
        match String::from_utf8(raw.clone()) {
            Ok(s) => Ok(DecodedValue::new(raw, s)),
            Err(_) => {
                let display = raw.iter()
                    .map(|b| format!("{:02X}", b))
                    .collect::<Vec<_>>()
                    .join(" ");
                Ok(DecodedValue::new(raw, display))
            }
        }
    }
    
    fn encoding_type(&self) -> &EncodingType {
        &EncodingType::Utf8
    }
}

impl Default for Utf8Decoder {
    fn default() -> Self {
        Self::new()
    }
}
