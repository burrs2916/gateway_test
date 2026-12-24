//! 日志初始化：发布后按天轮转由部署侧接管，这里只装一层 fmt subscriber。

pub fn init() {
    // 采用 env_filter 关闭默认全量，避免边缘节点日志灌爆；RUST_LOG 可控。
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
}
