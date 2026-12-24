//! MAC 地址编码解码器

use super::{EncodingDecoder, EncodingType, DecodedValue};

pub struct MacDecoder;

impl MacDecoder {
    pub fn new() -> Self {
        Self
    }
}

impl EncodingDecoder for MacDecoder {
    fn decode(&self, data: &[u8], length: usize) -> Result<DecodedValue, String> {
        let bytes_to_read = std::cmp::min(6, std::cmp::min(length, data.len()));
        
        if bytes_to_read < 6 {
            return Err(format!("MAC 地址需要 6 字节，实际提供 {}", bytes_to_read));
        }
        
        let raw = data[..6].to_vec();
        
        let display = format!(
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5]
        );
        
        Ok(DecodedValue::new(raw, display))
    }
    
    fn encoding_type(&self) -> &EncodingType {
        &EncodingType::Mac
    }
}

impl Default for MacDecoder {
    fn default() -> Self {
        Self::new()
    }
}
