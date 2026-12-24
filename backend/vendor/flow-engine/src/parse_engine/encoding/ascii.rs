//! ASCII 编码解码器

use super::{EncodingDecoder, EncodingType, DecodedValue};

pub struct AsciiDecoder;

impl AsciiDecoder {
    pub fn new() -> Self {
        Self
    }
}

impl EncodingDecoder for AsciiDecoder {
    fn decode(&self, data: &[u8], length: usize) -> Result<DecodedValue, String> {
        if data.is_empty() {
            return Ok(DecodedValue::new(vec![], String::new()));
        }
        
        let bytes_to_read = std::cmp::min(length, data.len());
        let raw = data[..bytes_to_read].to_vec();
        
        let display: String = raw.iter()
            .map(|&b| {
                if b >= 0x20 && b <= 0x7E {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        
        Ok(DecodedValue::new(raw, display))
    }
    
    fn encoding_type(&self) -> &EncodingType {
        &EncodingType::Ascii
    }
}

impl Default for AsciiDecoder {
    fn default() -> Self {
        Self::new()
    }
}
