//! 统一错误类型。连接类错误与数据类错误分开，便于引擎决定重试还是丢弃。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    /// 库型已识别但当前编译档位没有对应驱动。
    #[error("{0}")]
    FeatureDisabled(String),
    /// 库型本身不在支持范围。
    #[error("{0}")]
    Unsupported(String),
    /// 连接建立失败（可重试）。
    #[error("连接失败: {0}")]
    Connect(String),
    /// 语句执行失败（多为数据或语法问题，丢弃并告警）。
    #[error("执行失败: {0}")]
    Query(String),
    /// 超时（可重试）。
    #[error("操作超时（{0} 毫秒）")]
    Timeout(u64),
    /// 配置不完整。
    #[error("配置无效: {0}")]
    Config(String),
    #[error("内部错误: {0}")]
    Internal(String),
}

impl DbError {
    /// 连接类错误可重试，数据类错误不该重试。
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            DbError::Connect(_) | DbError::Timeout(_) | DbError::Internal(_)
        )
    }

    /// 前端可直接展示的中文说明。
    pub fn message(&self) -> String {
        self.to_string()
    }
}