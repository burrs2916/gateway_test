//! 原始字节编码解码器

use super::{EncodingDecoder, EncodingType, DecodedValue};

pub struct RawDecoder;

impl RawDecoder {
    pub fn new() -> Self {
        Self
    }
}

impl EncodingDecoder for RawDecoder {
    fn decode(&self, data: &[u8], length: usize) -> Result<DecodedValue, String> {
        if data.is_empty() {
            return Ok(DecodedValue::new(vec![], String::new()));
        }
        
        let bytes_to_read = std::cmp::min(length, data.len());
        let raw = data[..bytes_to_read].to_vec();
        
        let display = raw.iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");
        
        Ok(DecodedValue::new(raw, display))
    }
    
    fn encoding_type(&self) -> &EncodingType {
        &EncodingType::Raw
    }
}

impl Default for RawDecoder {
    fn default() -> Self {
        Self::new()
    }
}
