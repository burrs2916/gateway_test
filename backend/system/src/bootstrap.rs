//! 系统引导：加载配置 → 装配应用服务 → 挂 HTTP 控制面 → 监听 → 优雅关闭。

use std::sync::Arc;
use application::FlowRuntimeService;
use crate::config::Config;

pub async fn bootstrap() -> anyhow::Result<()> {
    let config = Config::load(".");
    crate::logging::init();

    // 流程服务从 gateway/ 读发布产物；root 即工程根（编辑器发布产物所在）。
    let service = Arc::new(FlowRuntimeService::start(".").await);
    let app = api::router(service, config.security());

    let bind = config.bind_addr();
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .unwrap_or_else(|e| panic!("绑定网关地址 {bind} 失败: {e}"));
    tracing::info!(addr = %listener.local_addr()?, "gateway listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(crate::shutdown::wait_signal())
        .await?;
    Ok(())
}
