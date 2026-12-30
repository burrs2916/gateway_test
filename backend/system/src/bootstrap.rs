//! 系统引导：加载配置 → 装配端口实现（组合根）→ 挂 HTTP 控制面 → 监听 → 优雅关闭。
//!
//! 组合根是唯一同时认识「用例（application）」与「实现（infrastructure）」的地方：
//! 读盘仓库与静态资源在这里注入，application / api 都不直接依赖 infrastructure。

use std::sync::Arc;

use application::ports::{FlowRepository, StaticAssets};
use application::FlowRuntimeService;
use infrastructure::{FileFlowRepository, FsStaticAssets};

use crate::config::Config;

pub async fn bootstrap() -> anyhow::Result<()> {
    let config = Config::load(".");
    crate::logging::init();

    // 根目录 = 工程根（编辑器发布产物 gateway/ 与 frontend/dist 所在）。
    let repo: Arc<dyn FlowRepository> = Arc::new(FileFlowRepository::new("."));
    let assets: Arc<dyn StaticAssets> = Arc::new(FsStaticAssets::new("."));
    let service = Arc::new(FlowRuntimeService::start(repo, assets).await);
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
