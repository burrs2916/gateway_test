# GitHub 配置与产物拉取 · 第三方 AI 操作指南

> 本文件单独说明：本网关的 GitHub 配置在哪里、Actions 双通道产物怎么分、外部 AI 如何把编译产物拉到本地集中管理。
> 给第三方 AI Agent / AI 工具读；人读凭据细节见 `GITHUB-SECRETS.md`，机器可读全量动作见 `idaqcraft/agent-api/actions.json`。

## 1. 配置在哪（真相源）

- `gateway/github-config.json` —— 新建网关时填写并归一化的配置：`repo`（owner/repo）、`repoRef`、`branch`、`actionsEnabled`、`releaseOnTag`、`workflow`。这是 GitHub 配置的唯一真源，改后重新发布即生效。
- `.github/workflows/build.yml` —— Actions 默认模版，按上面配置参数化；四平台（Linux x86_64 / Windows x86_64 / macOS aarch64+x64）编译。
- 编辑器里同一份配置在场景 `metadata.github`，可用 Agent API 动作 `github_config_read` 现读，不必直接翻文件。

## 2. 双通道产物怎么分

| 通道 | 触发 | 产物形态 | 版本标签 | 下载鉴权 |
| --- | --- | --- | --- | --- |
| 测试版 `test` | push / PR 到配置分支 | Actions artifact（名带 `TEST-`） | `TEST-<run号>` | 必须 token（GitHub 对 artifact 下载的硬限制） |
| 正式版 `release` | 打 `v*` tag | GitHub Release 的 assets | tag 名（如 `v1.0.0`） | 公开库免 token；私密库需 token |

## 3. 外部 AI 如何做（三步，全部走本地 Agent API）

通过 `POST /canvas-ops` 或 MCP 调用（端点是运行时现生成的，先读 `idaqcraft/agent-api/project.json`，不许猜端口）：

1. `github_config_read`（零入参）→ 拿到 `repo` / `repoRef` / `branch` / `targetDir` / 双通道说明。先确认这个网关绑了哪个仓库、产物会落到哪个工程目录。
2. `github_artifacts_list { channel: "test" | "release" }` → 列出该通道可拉取产物，按版本分组，每版本带平台 chips 与产物 `id`。只列不下载。
    - `channel=test` 看测试版（push/PR 编译）；`channel=release` 看正式版（v* tag 发布）。
3. `github_artifacts_pull { channel, version, ids? }` → 把该版本产物拉到工程根 `releases/<channel>/<version>/<platform>/`。
    - `version` 取 list 回包的版本标签；`ids` 省略＝拉该版本全部平台产物，也可只传选中的 `id` 数组。
    - 下载→解两层包→写 `releases/manifest.json` 去重：已拉过的版本会跳过，不覆盖既有产物。

## 4. token 纪律（重要）

- 外部 AI **不传也不接触 token**：三枚动作的入参里没有 token。测试版下载需要的 token 由前端从**本机** localStorage 注入请求。
- 若 `github_artifacts_list/pull` 报「需要 token / 401 / 403」，说明本机还没填：请在智能数采边缘网关界面打开该网关的「代码工程 → GitHub 产物」面板填一次 PAT（只存本机，不写工程、不进场景配置）。正式版公开库无需此步。
- 编译与 Release 用 Actions 自带 `GITHUB_TOKEN`，无需手配；本地 push 用 PAT 只存本机 Git 凭据。任何 token 都不落工程文件。

## 5. 边界与红线

- 这三枚动作只**读配置、列产物、取回已编译产物**，不触发编译、不发布、不装机——构建/发布/装机始终是用户在界面里的按钮。
- `github_artifacts_pull` 写工程 `releases/` 目录（非画布 IR），不改流程与场景；禁进 `plan_apply` 批量清单。
- 某版本拉不下来先确认：产物是否过期（Actions artifact 有保留期）、仓库是否可达、token 是否有效（测试版）。
