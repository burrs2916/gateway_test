# backend — 网关运行时（DDD 8-crate workspace）

编译产出一个可脱离桌面壳、独立部署的网关守护进程。分层：

- `src/main.rs`：bin 入口（根即 bin 包），只调 `system::bootstrap`。
- `system/`：引导、配置(`config.toml` 含 `[security]` 安全段)、日志、优雅关停。
- `api/`：HTTP 控制面(CORS 白名单 + Bearer token)、`http in` 端点、静态前端托管、SSE。
- `application/`：用例编排，每个 tab 流程一个独立 `FlowEngine`。
- `domain/`：纯快照模型。
- `common/`：共享常量与 `SecurityConfig`。
- `vendor/flow-engine/`：流程执行内核（同核共享，发布时由编辑器拷入）。
- `infrastructure/`：读盘 `gateway/flows.json` 与 `gateway/capability-manifest.json`。
- `vendor/db-driver/`：内核的 path 依赖。

## 配置与运行

监听地址在 `config.toml` 的 `[http]` 配（bind/port），环境变量 `GATEWAY_BIND` / `GATEWAY_HOST` / `GATEWAY_PORT` 可覆写。
安全策略在 `[security]`：`cors_origins` 源白名单、`auth_token` Bearer token（留空不启用，`/health` 豁免）。

```bash
cargo build --release
./target/release/<工程名>         # 默认 0.0.0.0:8084
curl http://127.0.0.1:8084/health
```
