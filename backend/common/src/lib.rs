//! 共享常量与类型别名：各层都可依赖，不反向依赖任何业务层。

pub type FlowId = String;

pub const DEFAULT_BIND: &str = "0.0.0.0";
pub const DEFAULT_PORT: u16 = 8084;

/// 安全策略：由 system::config 从 config.toml [security] 解析，api 层消费。
/// 默认放开 CORS、不启用 token——保持本地编辑器直连开箱即用；生产可收紧。
#[derive(Debug, Clone)]
pub struct SecurityConfig {
    pub cors_origins: Vec<String>,
    pub auth_token: String,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        SecurityConfig { cors_origins: vec!["*".into()], auth_token: String::new() }
    }
}
