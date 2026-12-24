//! 编码解码模块
//! 
//! 提供各种数据编码的解码处理器实现

mod hex;
mod uint;
mod ipv4;
mod mac;
mod ascii;
mod utf8;
mod raw;

pub use hex::HexDecoder;
pub use uint::UintDecoder;
pub use ipv4::Ipv4Decoder;
pub use mac::MacDecoder;
pub use ascii::AsciiDecoder;
pub use utf8::Utf8Decoder;
pub use raw::RawDecoder;

use std::collections::HashMap;
use std::sync::Arc;

/// 编码类型
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EncodingType {
    Hex,
    Uint,
    Ipv4,
    Mac,
    Ascii,
    Utf8,
    Raw,
}

impl EncodingType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "hex" | "Hex" | "HEX" => Some(EncodingType::Hex),
            "uint" | "Uint" | "UINT" => Some(EncodingType::Uint),
            "ipv4" | "Ipv4" | "IPV4" => Some(EncodingType::Ipv4),
            "mac" | "Mac" | "MAC" => Some(EncodingType::Mac),
            "ascii" | "Ascii" | "ASCII" => Some(EncodingType::Ascii),
            "utf8" | "Utf8" | "UTF8" => Some(EncodingType::Utf8),
            "raw" | "Raw" | "RAW" => Some(EncodingType::Raw),
            _ => None,
        }
    }
}

/// 解码结果
#[derive(Debug, Clone)]
pub struct DecodedValue {
    pub raw: Vec<u8>,
    pub display: String,
}

impl DecodedValue {
    pub fn new(raw: Vec<u8>, display: String) -> Self {
        Self { raw, display }
    }
    
    pub fn from_u64(value: u64, bytes: usize) -> Self {
        let raw = value.to_be_bytes()[8-bytes..].to_vec();
        let display = value.to_string();
        Self { raw, display }
    }
}

/// 编码处理器 trait
pub trait EncodingDecoder: Send + Sync {
    fn decode(&self, data: &[u8], length: usize) -> Result<DecodedValue, String>;
    fn encoding_type(&self) -> &EncodingType;
}

/// 编码处理器注册表
pub struct EncodingHandlerRegistry {
    handlers: HashMap<EncodingType, Arc<dyn EncodingDecoder>>,
}

impl EncodingHandlerRegistry {
    pub fn new() -> Self {
        let mut handlers = HashMap::new();
        
        handlers.insert(EncodingType::Hex, Arc::new(HexDecoder::new()) as Arc<dyn EncodingDecoder>);
        handlers.insert(EncodingType::Uint, Arc::new(UintDecoder::new()) as Arc<dyn EncodingDecoder>);
        handlers.insert(EncodingType::Ipv4, Arc::new(Ipv4Decoder::new()) as Arc<dyn EncodingDecoder>);
        handlers.insert(EncodingType::Mac, Arc::new(MacDecoder::new()) as Arc<dyn EncodingDecoder>);
        handlers.insert(EncodingType::Ascii, Arc::new(AsciiDecoder::new()) as Arc<dyn EncodingDecoder>);
        handlers.insert(EncodingType::Utf8, Arc::new(Utf8Decoder::new()) as Arc<dyn EncodingDecoder>);
        handlers.insert(EncodingType::Raw, Arc::new(RawDecoder::new()) as Arc<dyn EncodingDecoder>);
        
        Self { handlers }
    }
    
    pub fn get(&self, encoding: &EncodingType) -> Option<Arc<dyn EncodingDecoder>> {
        self.handlers.get(encoding).cloned()
    }
    
    pub fn decode(&self, data: &[u8], encoding: &EncodingType, length: usize) -> Result<DecodedValue, String> {
        match self.get(encoding) {
            Some(handler) => handler.decode(data, length),
            None => Err(format!("不支持的编码类型: {:?}", encoding)),
        }
    }
}

impl Default for EncodingHandlerRegistry {
    fn default() -> Self {
        Self::new()
    }
}
