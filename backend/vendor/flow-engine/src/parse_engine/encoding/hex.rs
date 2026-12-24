//! HEX 编码解码器

use super::{EncodingDecoder, EncodingType, DecodedValue};

pub struct HexDecoder;

impl HexDecoder {
    pub fn new() -> Self {
        Self
    }
}

impl EncodingDecoder for HexDecoder {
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
        &EncodingType::Hex
    }
}

impl Default for HexDecoder {
    fn default() -> Self {
        Self::new()
    }
}
