//! catch 错误捕获执行器（P0-7，2026-12-03）。
//!
//! 功能语义 1:1 对齐 Node-RED `25-catch.js`：catch 节点本体是恒等透传——
//! 真正的机制在 FlowEngine 错误路由（engine.rs `route_error`）：任意节点
//! transform/poll 失败时，构造错误消息
//! `{error: {source: {id, type, name}, message}}` 投递给**监听该节点的 catch 节点**，
//! catch 再透传到自己的下游（告警流/日志流）。
//!
//! `scope` 配置：数组 = 只监听指定节点 id；空/缺省 = 监听同 tab 全部非 config 节点。
//! 无 catch 监听时引擎保留 warn 日志（错误不静默，也不传 Null 污染下游）。

use serde_json::Value;

use crate::graph::RuntimeNode;
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

pub struct CatchExec;

impl NodeExecutor for CatchExec {
    fn handles(&self) -> &'static str {
        "idaq-catch"
    }

    fn kind(&self) -> crate::graph::NodeKind {
        crate::graph::NodeKind::Pass
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        tracing::debug!(node = %node.id, "flow catch received error message");
        Ok(TransformOut::Value(payload))
    }
}
