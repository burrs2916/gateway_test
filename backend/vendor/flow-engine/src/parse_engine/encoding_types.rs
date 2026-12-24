use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum EncodingType {
    #[serde(rename = "uint")]
    Uint,
    #[serde(rename = "raw")]
    Raw,
    #[serde(rename = "utf8")]
    Utf8,
    #[serde(rename = "hex")]
    Hex,
    #[serde(rename = "ipv4")]
    Ipv4,
    #[serde(rename = "mac")]
    Mac,
    #[serde(rename = "ascii")]
    Ascii,
}

impl EncodingType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "uint" => Some(Self::Uint),
            "raw" => Some(Self::Raw),
            "utf8" => Some(Self::Utf8),
            "hex" => Some(Self::Hex),
            "ipv4" => Some(Self::Ipv4),
            "mac" => Some(Self::Mac),
            "ascii" => Some(Self::Ascii),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DecodedValue {
    pub raw: Vec<u8>,
    pub display: String,
}

impl DecodedValue {
    pub fn new(raw: Vec<u8>, display: String) -> Self {
        Self { raw, display }
    }
}
