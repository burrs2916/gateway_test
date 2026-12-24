//! 配置加载：config.toml 优先，环境变量覆写（发布=产品的配置窗口）。

use std::path::Path;
use serde::Deserialize;
use common::{DEFAULT_BIND, DEFAULT_PORT, SecurityConfig};

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub http: HttpConfig,
    #[serde(default)]
    pub security: SecurityConfigRaw,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HttpConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

fn default_bind() -> String { DEFAULT_BIND.into() }
fn default_port() -> u16 { DEFAULT_PORT }

impl Default for HttpConfig {
    fn default() -> Self { HttpConfig { bind: default_bind(), port: default_port() } }
}

/// config.toml 里的 security 原始形态；转成 common::SecurityConfig 给 api 层用。
#[derive(Debug, Clone, Deserialize)]
pub struct SecurityConfigRaw {
    #[serde(default = "default_cors")]
    pub cors_origins: Vec<String>,
    #[serde(default)]
    pub auth_token: String,
}
impl Default for SecurityConfigRaw {
    fn default() -> Self { SecurityConfigRaw { cors_origins: default_cors(), auth_token: String::new() } }
}
fn default_cors() -> Vec<String> { vec!["*".into()] }

impl Default for Config {
    fn default() -> Self {
        Config {
            http: HttpConfig { bind: default_bind(), port: default_port() },
            security: SecurityConfigRaw { cors_origins: default_cors(), auth_token: String::new() },
        }
    }
}

impl Config {
    /// 读 config.toml（缺失/非法回退默认值，不阻断启动）。
    pub fn load(root: &str) -> Self {
        let path = Path::new(root).join("config.toml");
        let Ok(raw) = std::fs::read_to_string(&path) else { return Config::default(); };
        match toml::from_str::<Config>(&raw) {
            Ok(c) => c,
            Err(e) => { tracing::warn!(error = %e, "config.toml 非法，使用默认监听地址"); Config::default() }
        }
    }

    /// 安全策略：转成 common::SecurityConfig（api 层消费，无反向依赖）。
    pub fn security(&self) -> SecurityConfig {
        SecurityConfig { cors_origins: self.security.cors_origins.clone(), auth_token: self.security.auth_token.clone() }
    }

    /// 最终监听地址：GATEWAY_BIND 全量优先，否则 GATEWAY_HOST/PORT 覆写 config.toml。
    pub fn bind_addr(&self) -> String {
        if let Ok(b) = std::env::var("GATEWAY_BIND") {
            if !b.trim().is_empty() { return b; }
        }
        let host = std::env::var("GATEWAY_HOST").unwrap_or_else(|_| self.http.bind.clone());
        let port = std::env::var("GATEWAY_PORT").unwrap_or_else(|_| self.http.port.to_string());
        format!("{host}:{port}")
    }
}
