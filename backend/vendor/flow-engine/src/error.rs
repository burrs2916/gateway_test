//! 流程领域错误与缺陷模型（领域层：零运行时依赖；随同核 crate 共享）。

use serde::Serialize;

/// 结构闸缺陷（与 TS `FlowValidationError` 对齐；code 用字符串避免跨端枚举漂移）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FlowDefect {
    pub code: String,
    pub path: String,
    pub message: String,
}

impl FlowDefect {
    pub fn new(
        code: impl Into<String>,
        path: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            path: path.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FlowError {
    #[error("flow validation failed: {0:?}")]
    Validation(Vec<FlowDefect>),
    #[error("unknown flow container: {0}")]
    UnknownFlow(String),
    #[error("unknown node type: {0}")]
    UnknownType(String),
    #[error("duplicate node id: {0}")]
    DuplicateId(String),
    #[error("wire target is not a routable node: {0} -> {1}")]
    WireTarget(String, String),
    #[error("flow engine is stopped or node is gone: {0}")]
    Stopped(String),
    #[error("node config invalid: {0}")]
    Config(String),
    /// 运行期故障：串口 / 网络 / 对端协议不合法等**外部环境**问题。
    /// 与 `Config`（用户配置写错，重试无用）区分开：这类错误归 engine 的退避重试，
    /// 环境恢复后同一部署应自动连回。文案里必须带上是哪个端点/端口出的问题。
    #[error("node runtime error: {0}")]
    Runtime(String),
}

pub type FlowResult<T> = Result<T, FlowError>;
