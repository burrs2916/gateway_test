//! IPv4 地址编码解码器

use super::{EncodingDecoder, EncodingType, DecodedValue};

pub struct Ipv4Decoder;

impl Ipv4Decoder {
    pub fn new() -> Self {
        Self
    }
}

impl EncodingDecoder for Ipv4Decoder {
    fn decode(&self, data: &[u8], length: usize) -> Result<DecodedValue, String> {
        let bytes_to_read = std::cmp::min(4, std::cmp::min(length, data.len()));
        
        if bytes_to_read < 4 {
            return Err(format!("IPv4 地址需要 4 字节，实际提供 {}", bytes_to_read));
        }
        
        let raw = data[..4].to_vec();
        
        let display = format!(
            "{}.{}.{}.{}",
            raw[0], raw[1], raw[2], raw[3]
        );
        
        Ok(DecodedValue::new(raw, display))
    }
    
    fn encoding_type(&self) -> &EncodingType {
        &EncodingType::Ipv4
    }
}

impl Default for Ipv4Decoder {
    fn default() -> Self {
        Self::new()
    }
}
