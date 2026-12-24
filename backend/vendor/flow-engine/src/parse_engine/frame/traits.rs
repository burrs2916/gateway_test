//! 帧解析器 Trait 定义
//!
//! 定义统一的帧解析器接口，支持动态注册和扩展

use crate::parse_engine::frame::FrameParserConfig;
use crate::parse_engine::frame::ParsedFrame;

/// 帧解析器 Trait
///
/// 所有帧解析器都必须实现此 Trait
pub trait FrameParser: Send + Sync {
    /// 解析数据帧
    ///
    /// # 参数
    /// - `data`: 原始数据
    /// - `config`: 帧解析配置
    ///
    /// # 返回
    /// 解析后的帧数据
    fn parse_frame(&self, data: &[u8], config: &FrameParserConfig) -> ParsedFrame;

    /// 获取解析器名称
    ///
    /// # 返回
    /// 解析器的唯一标识符（如 "header_trailer"）
    fn name(&self) -> &str;

    /// 获取解析器描述
    ///
    /// # 返回
    /// 解析器的描述信息
    fn description(&self) -> &str {
        "默认帧解析器"
    }
}
