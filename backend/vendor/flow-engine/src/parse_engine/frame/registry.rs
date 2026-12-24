//! 帧解析器注册表
//!
//! 支持动态注册和获取帧解析器

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use super::traits::FrameParser;

/// 帧解析器注册表
///
/// 用于管理所有可用的帧解析器，支持动态注册
pub struct FrameParserRegistry {
    parsers: RwLock<HashMap<String, Arc<dyn FrameParser>>>,
}

impl FrameParserRegistry {
    /// 创建新的注册表
    pub fn new() -> Self {
        Self {
            parsers: RwLock::new(HashMap::new()),
        }
    }

    /// 注册帧解析器
    ///
    /// # 参数
    /// - `name`: 解析器名称（如 "header_trailer"）
    /// - `parser`: 解析器实例
    ///
    /// # 示例
    /// ```ignore
    /// registry.register("header_trailer", Box::new(HeaderTrailerParser::new()));
    /// ```
    pub fn register(&self, name: &str, parser: Arc<dyn FrameParser>) {
        if let Ok(mut parsers) = self.parsers.write() {
            let name_lower = name.to_lowercase();
            parsers.insert(name_lower, parser);
        }
    }

    /// 获取帧解析器
    ///
    /// # 参数
    /// - `name`: 解析器名称
    ///
    /// # 返回
    /// 解析器实例（如果存在）
    pub fn get(&self, name: &str) -> Option<Arc<dyn FrameParser>> {
        self.parsers.read().ok().and_then(|parsers| parsers.get(name).cloned())
    }

    /// 获取所有已注册的解析器名称
    ///
    /// # 返回
    /// 解析器名称列表
    pub fn list_parsers(&self) -> Vec<String> {
        self.parsers.read().ok().map(|parsers| parsers.keys().cloned().collect()).unwrap_or_default()
    }

    /// 检查解析器是否已注册
    ///
    /// # 参数
    /// - `name`: 解析器名称
    ///
    /// # 返回
    /// 是否已注册
    pub fn has_parser(&self, name: &str) -> bool {
        self.parsers.read().ok().map(|parsers| parsers.contains_key(name)).unwrap_or(false)
    }
}

impl Default for FrameParserRegistry {
    fn default() -> Self {
        Self::new()
    }
}
