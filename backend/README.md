# backend — 网关运行时（DDD 分层 · 端口/适配器）

编译产出一个可脱离桌面壳、独立部署的网关守护进程。分层与依赖方向：

| 层 | 目录 | 职责 |
| --- | --- | --- |
| 入口 | `src/main.rs` | bin 入口（根即 bin 包），只调 `system::bootstrap`。 |
| 组合根 | `system/` | 引导、配置（`config.toml` 含 `[security]` 安全段）、日志、优雅关停；**唯一装配端口实现的地方**。 |
| 接口层 | `api/` | HTTP 控制面（CORS 白名单 + Bearer token）、`http in` 端点、静态前端托管、SSE。只做 HTTP 适配。 |
| 应用层 | `application/` | 用例编排（每个 tab 流程一个独立 `FlowEngine`）+ 端口 trait（`ports`：`FlowRepository` / `StaticAssets`）。 |
| 领域层 | `domain/` | 纯模型与规则：`FlowSnapshot`、运行态调参白名单与校验、`http in` 路由发现。不碰 IO。 |
| 基础设施 | `infrastructure/` | 端口实现：读 `gateway/flows.json`、`gateway/capability-manifest.json`、`gateway/flows.index.json`；写 `gateway/runtime-overrides.json`；`frontend/dist` 静态资源（含路径穿越防护）。 |
| 共享 | `common/` | 共享常量与 `SecurityConfig`。 |
| 内核 | `vendor/flow-engine/` | 流程执行内核（同核共享，发布时由编辑器拷入）。 |
| 内核依赖 | `vendor/db-driver/` | 内核的 path 依赖。 |

依赖方向（只许自上而下，禁止反向）：

```
system ──▶ api ──▶ application ──▶ domain
   │                  ▲
   └──▶ infrastructure┘   （实现 application::ports，不反向依赖 api）
```

- `application` 与 `api` **不依赖 `infrastructure`**：用例只认端口 trait，由 `system::bootstrap` 注入具体实现。
- 规则（校验、路由发现）在 `domain`，可脱离引擎与文件系统单测。
- 新增读盘/写盘能力：先在 `application::ports` 加 trait，再在 `infrastructure` 实现，最后在 `system` 装配。

## 测试

```bash
cargo test  --manifest-path backend/Cargo.toml        # 单元测试 + 集成测试（domain / application / infrastructure / api）
cargo clippy --manifest-path backend/Cargo.toml --workspace --exclude flow-engine --exclude db-driver --all-targets --no-deps -- -D warnings
```

集成测试都在 `*/tests/` 下，用内存实现注入端口（不碰磁盘、不起真实端口），CI 两个平台都跑 `cargo test`。

## 配置与运行

监听地址在 `config.toml` 的 `[http]` 配（bind/port），环境变量 `GATEWAY_BIND` / `GATEWAY_HOST` / `GATEWAY_PORT` 可覆写。
安全策略在 `[security]`：`cors_origins` 源白名单、`auth_token` Bearer token（留空不启用，`/health` 豁免）。

```bash
cargo build --release
./target/release/<工程名>         # 默认 0.0.0.0:8084
curl http://127.0.0.1:8084/health
```
