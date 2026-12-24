//! 无符号整数编码解码器

use super::{EncodingDecoder, EncodingType, DecodedValue};

pub struct UintDecoder;

impl UintDecoder {
    pub fn new() -> Self {
        Self
    }
}

impl EncodingDecoder for UintDecoder {
    fn decode(&self, data: &[u8], length: usize) -> Result<DecodedValue, String> {
        if data.is_empty() {
            return Ok(DecodedValue::new(vec![], String::new()));
        }
        
        let bytes_to_read = std::cmp::min(length, data.len());
        let raw = data[..bytes_to_read].to_vec();
        
        let value = match bytes_to_read {
            1 => data[0] as u64,
            2 => u16::from_be_bytes([data[0], data[1]]) as u64,
            4 => u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as u64,
            8 => u64::from_be_bytes([data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7]]),
            _ => {
                let mut value: u64 = 0;
                for i in 0..bytes_to_read {
                    value = (value << 8) | (data[i] as u64);
                }
                value
            }
        };
        
        Ok(DecodedValue::new(raw, value.to_string()))
    }
    
    fn encoding_type(&self) -> &EncodingType {
        &EncodingType::Uint
    }
}

impl Default for UintDecoder {
    fn default() -> Self {
        Self::new()
    }
}
