//! 网关可执行入口：只做一件事——把控制权交给 system::bootstrap。
//! 一个网关 = 一个可执行程序；配置窗口配端口，部署即正式服务。

use system::bootstrap::bootstrap;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    bootstrap().await
}
