//! 帧解析器工厂
//!
//! 根据配置动态选择和调用帧解析器

use std::sync::Arc;
use super::traits::FrameParser;
use super::registry::FrameParserRegistry;
use super::{FrameParserConfig, ParsedFrame};

/// 帧解析器工厂
///
/// 负责根据配置动态选择合适的帧解析器
pub struct FrameParserFactory {
    registry: Arc<FrameParserRegistry>,
}

impl FrameParserFactory {
    /// 创建新的工厂实例
    ///
    /// # 返回
    /// 带有默认解析器注册的工厂
    pub fn new() -> Self {
        let factory = Self {
            registry: Arc::new(FrameParserRegistry::new()),
        };

        factory.register_default_parsers();
        factory
    }

    /// 注册默认的帧解析器
    fn register_default_parsers(&self) {
        use super::header_trailer::HeaderTrailerParser;
        use super::header_length::HeaderLengthParser;
        use super::fixed_length::FixedLengthParser;
        use super::delimiter::DelimiterParser;
        use super::json::JsonParser;

        self.registry.register("header_trailer", Arc::new(HeaderTrailerParser::new()));
        self.registry.register("header_length", Arc::new(HeaderLengthParser::new()));
        self.registry.register("fixed_length", Arc::new(FixedLengthParser::new()));
        self.registry.register("delimiter", Arc::new(DelimiterParser::new()));
        self.registry.register("json", Arc::new(JsonParser::new()));
    }

    /// 解析数据帧
    ///
    /// # 参数
    /// - `data`: 原始数据
    /// - `config`: 帧解析配置
    ///
    /// # 返回
    /// 解析后的帧数据
    pub fn parse(&self, data: &[u8], config: &FrameParserConfig) -> ParsedFrame {
        let mode = config.frame_detection
            .as_deref()
            .unwrap_or("header_trailer")
            .to_lowercase();

        match self.registry.get(&mode) {
            Some(parser) => parser.parse_frame(data, config),
            None => {
                tracing::warn!("不支持的帧识别模式: {}, 使用默认的 header_trailer", mode);
                let default_parser = self.registry.get("header_trailer");
                match default_parser {
                    Some(parser) => parser.parse_frame(data, config),
                    None => ParsedFrame {
                        header: None,
                        common_fields: crate::parse_engine::field::ParsedCommonFields {
                            fields: std::collections::HashMap::new(),
                            raw_data: data.to_vec(),
                        },
                        data_field: vec![],
                        trailer: None,
                        success: false,
                        error: Some(format!("未找到默认的 header_trailer 解析器")),
                    }
                }
            }
        }
    }

    /// 注册自定义帧解析器
    ///
    /// # 参数
    /// - `name`: 解析器名称
    /// - `parser`: 解析器实例
    pub fn register_custom_parser(&self, name: String, parser: Arc<dyn FrameParser>) {
        tracing::info!("注册自定义帧解析器: {}", name);
        self.registry.register(&name, parser);
    }

    /// 获取注册表引用
    ///
    /// # 返回
    /// 帧解析器注册表的引用
    pub fn registry(&self) -> &Arc<FrameParserRegistry> {
        &self.registry
    }
}

impl Default for FrameParserFactory {
    fn default() -> Self {
        Self::new()
    }
}
