<!-- idaqcraft-agent-entry -->
# AGENTS.md — 第三方 AI 助手入口（智能数采边缘网关工程）

本目录是智能数采边缘网关（idaq-craft）托管的工程：`idaqcraft/` 是工具自留件，
其余是工程本体与业务源码。动手前先读契约，别猜路径、别猜端口。

## 进目录第一件事

1. 读 `idaqcraft/agent-api/project.json` — 目录上下文：projectDir / endpoint / contractDir、
   身份校验期望、工程红线；它也是运行时现生成的动态件，比任何端口惯例都可信。
   其中的 `progress` 段是当前开发进度（stage / done / inProgress / next / handoff）——接手先看它。
2. 读 `idaqcraft/agent-api/README.md` — 调用契约：HTTP 端点与请求形态、动作词表
   （`actions.json`）、参数口径、来源闸/确认闸规则、组件能力普查。
3. 连上端点后先 `GET /health`，核对 `product=="idaq-craft"`（产品身份标识，恒为此值）且 `contractDigest`
   与 `project.json` 相同，否则说明连到同机别的服务或拿到过期契约，立即停止。
   本项目两块设计面的全量实现细节：网关编辑看 `gateway-api.json`，空间大屏看 `studio-api.json`；
   冷启动只读 brief 是 `gateway-brief.json` / `studio-brief.json`，人读手册是同目录的
   `GATEWAY-API.md` / `STUDIO-API.md`。`component-api.json` / `component-brief.json` /
   `COMPONENT_API.md` 是从底座继承的通用组件目录，**不是本项目设计面**。
   产品智能主线（资产发现/AI 猜点/确权/部署/北向）未实现的环节见 `knownGaps`。
4. 冷启动没有打开编辑器也没关系：`scene_read` 直读场景清单，`scene_create {name}` 直建空白场景；
   要现场操控再 `scene_open` 打开编辑器，之后才轮到 view_add / component_add。
   空间大屏同理：`studio_overview` / `studio_scene_list` / `studio_scene_get` 直读大屏场景库，
   `studio_scene_upsert` 直写；文件 profile 与发布包另走 `screen_set` / `screen_publish`。
   工程目录里的流程清单直接读 `gateway/flows.index.json`（flowId → 流程名/是否隐藏/节点清单/连线）；
   引擎真源是同目录的 `gateway/flows.json`（节点 `z` 即 flowId）。
5. 调零入参的 `capabilities`：一次拿全逐动作 `argsSchema`、护栏位、真缺口与能力计数；
   这是控制面的自描述入口，别靠猜动作名与参数。
6. 两个编辑器 Tab 都有同款读视图：`api_book_list`（接口册 + 引用计数）、`event_map`（组件级/全局事件图谱）；
   写仍走 `datasource_*` / `event_*`，别自己拼第二套口径。
7. 事件要"先定义、再绑定"：`event_definition_add` → `event_bind` 带 `definitionId`；
   改定义不回改既有绑定副本，删仍被引用的定义必须 `confirm:true`。
   大屏场景/分组删除（studio_scene_delete / studio_category_delete）同样是 DB 级不可逆，必须 confirm。
8. 改坏了用 `editor_undo` / `editor_redo`（组件/图层/画布/事件定义）或 `checkpoint_restore`（其余范围）回退；
   要知道谁在何时调过什么，用 `audit_read` 读外部调用审计账（只覆盖 HTTP/MCP）。

## 硬性规则（服务端闸门会执法）

- **构建桌面 App / 发布 / 装机始终是用户在智能数采边缘网关界面的按钮**，AI 不代点。
- 破坏性动作（`actions.json` 里 `destructive` / `confirmRequired` 为真）必须带
  `args.confirm=true`；不带 flag 是终态错误，重试也不会执行。
- 来源闸只允许本机 Host/Origin 与回环端口；`?token=` 默认关闭，token 走
  `Authorization: Bearer`，不要把 token 写进 URL 或日志。
- 组件/图层/画布回退用 `editor_undo` / `editor_redo`（走编辑器历史栈）；主题/API/视图/数据源
  与磁盘写的回退只能用 `checkpoint_restore`——写动作族动手前会自动存一版检查点。
- 组件配置键不得虚构：写前查 `component_schema` / `component-brief.json`；
  契约里没有的能力按 `actions.json.knownGaps` 如实说明，不要靠猜。
- 不手改 `idaqcraft/agent-api/` 下十四件契约；过期由工具侧重新落盘。
- stdio-only 客户端（Claude Desktop 等）用 `idaqcraft/agent-api/mcp-stdio-bridge.mjs`，它只做转发，不另造语义。
