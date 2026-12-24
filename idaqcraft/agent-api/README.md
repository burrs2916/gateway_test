# 对外智能体接口说明（Agent API · `agent-api`）

本目录是**智能数采边缘网关**（idaq-craft）对**外部 AI 智能体**开放的接口契约家目录。
外部智能体（ChatGPT / Claude / Cursor 等）据此理解**网关流程编排**（节点/连线/部署/探针）与**空间大屏设计**（场景/组件/绑定/发布）的契约，
并通过本目录配套的**本地智能体端点**直接操控这两块设计面。
产品的智能主线是「资产发现 → 采样 → AI 猜点 → 人工复核确权 → 类型包固化 → 部署 → 边缘自治 → 北向报告」；这条链路尚未实现的环节按 `actions.json` 的 `knownGaps` 如实列出，不许按网站编辑器想象它已暴露。

> **自动放置说明**：`workdir_bind` 绑定成功即自动把契约十四件套刷进 `<目录>/idaqcraft/agent-api/`（也可用 `contract_sync` 动作自助重刷）。当你把工程绑定到工作目录时，本契约会被**自动落一份**到工程根的
> `idaqcraft/agent-api/` 子目录（r64 定案：工具自留件全收进 `idaqcraft/` 一棵树（历史协议目录名，保持不变），
> 与工程主业务代码分开；准确位置以同目录 `project.json` 的 `contractDir` 字段为准）。
> 外部 AI Agent 在接管该项目时，直接读此处的 `actions.json` + `openapi.json` + 本说明
> 即可知道如何调用组装台接口，无需再联网找文档。工程根还会同轮写一份 `AGENTS.md` 作为
> 第三方 AI 客户端的入口引导（指路 + 硬规则浓缩；用户自写的同名文件不会被覆盖）。

## GitHub 配置与产物拉取（第三方 AI 如何做）

本网关的 GitHub 配置与双通道产物已作为 Agent API 正式暴露。冷启动按顺序：

1. `github_config_read`（零入参）→ 当前网关绑的仓库 `repo`/`repoRef`、分支、Actions 开关、产物落地目录 `targetDir`，以及双通道说明。
2. `github_artifacts_list { channel: "test" | "release" }` → 列可拉取产物（只列不下载），按版本分组带产物 `id`/平台/大小。`test`＝push/PR 的 artifact（名带 `TEST-`，需本机 token）；`release`＝`v*` tag 的 Release（公开库免 token）。
3. `github_artifacts_pull { channel, version, ids? }` → 拉到工程根 `releases/<channel>/<version>/<platform>/`，写 `manifest.json` 去重；`ids` 省略＝该版本全部平台产物。

**token 纪律**：三枚动作入参里没有 token，第三方 AI 不传也不接触；测试版下载所需 token 由前端从本机 localStorage 注入。报 401/403 时请在界面「代码工程 → GitHub 产物」面板填一次 PAT（只存本机）。这是取回已编译产物，不触发编译/发布/装机（红线不变）。

机器可读配置真相源是工程根 `gateway/github-config.json`；完整操作指南（含调用示例、双通道对照表、边界）是工程根 `GITHUB-AGENT.md`，随每个新建网关工程同轮落盘。**改配置请改 `github-config.json` 后重新发布，不要手改生成的 `build.yml`。**

## 零、先读这里（能力面与真缺口）

冷启动顺序，按此读不必猜：

1. `project.json` —— 实际端点（端口会顺延，**不许猜**）、`contractDir`、身份期望、红线边界，
   以及 `apiPaths` / `contractFiles` / `entryFile` / `capabilitiesSummary` / `howToUse` 等运行时目录上下文。
2. `actions.json` —— 动作全集，**每条带 `argsSchema`**（必填键 / 类型 / 枚举 / 上下限 / 缺省 /
   由谁应答），顶层另有 `knownGaps`：**本契约没有的能力逐条点名**，别靠猜用。
3. `openapi.json` 的 `x-capabilities` —— 能力计数（读/写各几枚、分组分布、禁进批处理集、
   冷启动即可调用的动作集）与 `knownGaps` 同源；`x-action-schemas` 是同一份形状表的另一张口。
4. 连上端点后先调 `capabilities`（零入参、Rust 就地应答）：一次拿到逐动作 `argsSchema`、
   护栏位、动作/组件计数、真缺口与 `contractDigest`，不必靠猜或翻全量手册。
5. 真要写之前用读动作现取口径：`overview` → `component_catalog` → `component_schema`。

两个编辑器 Tab 都有**同款只读读视图**：`api_book_list` 列全局接口册（含拼好的 URL 与 callApi 引用计数），
`event_map` 按组件级/全局图谱两种口径返回事件绑定；写仍走 `datasource_*` / `event_*` 既有动作，
读视图不另开写入口。

事件链路是「先定义、再绑定」：`event_definition_add/list/update/remove/refs` 管站点级定义，
`event_bind` 带 `definitionId` 绑定组件实例；改定义不回改既有绑定副本，删仍被引用的定义必须
`args.confirm=true`。`state` 触发源两端未实现，定义与绑定闸门都会当场拒绝。

冷启动不需要先有人打开编辑器：`scene_read` 从 SQLite 列场景，`scene_create {name}` 直建空白场景；
`scene_open` 打开后才有 `overview` 等现场操控面。场景 CRUD（`create/read/rename/duplicate/delete`）
由 Rust 直读 SQLite 应答；`scene_delete` 不可逆，必须 `confirm=true`，且只删 DB 行、不动磁盘工程目录。

## 目录内容

**落进工程 `idaqcraft/agent-api/` 的是十四件**（真源：Rust `CONTRACT_FILE_NAMES`，与前端 `AGENT_API_CONTRACT_FILES` 一字不差）：

| 文件 | 用途 |
| --- | --- |
| `README.md` | 本说明（随工程落盘，外部 AI 冷启动先读它）。 |
| `project.json` | **运行时现生成**：实际端点（端口会顺延）、`contractDir`、身份期望、红线边界、`apiPaths` / `contractFiles` / `entryFile` / `capabilitiesSummary` / `howToUse` / `sceneSource`。只信它与 `/health`。 |
| `actions.json` | 动作清单（name / category / sideEffect / planForbidden / purpose / **argsSchema** ＋ 顶层 **knownGaps**）—— Rust `build.rs` 的真相源，防漂移；MCP `tools/list` 的 `inputSchema` 就吃这份形状。 |
| `openapi.json` | **OpenAPI 3.1 文档**：描述本地 HTTP 端点的 `/canvas-ops`、`/mcp`、`/health`、`/openapi.json`；`x-capabilities` 给能力计数与真缺口。 |
| `component-brief.json` | 冷启动轻量投影（逐组件：名字/用途/可写键/`configFieldTypes`/`nestedItemKeys`/`knownLimitations`/信号/动作/纯布局旗标；顶层 `eventLinks` 说清本项目事件口径）——选型读它，写前用 `component_schema` 现取全量口径。 |
| `component-api.json` | 机器可读全量组件契约（信号/动作/schema/字段类型），需要逐字段核对时读它。 |
| `COMPONENT_API.md` | 人读全量组件手册，外部 AI 需要背景说明时读它。 |
| `mcp-stdio-bridge.mjs` | stdio-only 客户端（Claude Desktop 等）的本地桥；只转发，不另造语义。 |
| `gateway-api.json` | **网关编辑全量规格**：64 枚流程节点的 family/typeNo/端口/configSchema/defaultConfig/执行器状态/feature gate、配置节点、流程真源、相关动作。 |
| `GATEWAY-API.md` | 网关编辑的人读全量手册（与 `gateway-api.json` 同源生成）。 |
| `gateway-brief.json` | 网关编辑冷启动选型投影（按 family / typeNo 找节点）。 |
| `studio-api.json` | **大屏设计器全量规格**：SceneDSL、组件目录与 typeNo（条数现取 `studio-api.json.stats.components`，按类别/编号查用 `studio-brief.json`）、视图/图层/事件/绑定、库表、IPC 命令、相关动作、真源边界。 |
| `STUDIO-API.md` | 大屏设计器的人读全量手册。 |
| `studio-brief.json` | 大屏设计器冷启动选型投影（按类别 / typeNo 找组件）。 |

十四件都随新建网关工程同轮落盘；旧工程可 `contract_sync` 重刷到当前版本。

### 能力自描述动作 `capabilities`

零入参、只读、由 Rust 就地应答（不需要编辑器窗口）。回包 `data` 含：

- `actions[]`：逐动作 `name / category / purpose / sideEffect / planForbidden / destructive / confirmRequired / argsSchema`；
- `counts`：动作总数、读/写、禁批、破坏性、需确认、组件数；
- `contractDigest` / `contractFiles` / `entryFile` / `contractDir`：与工程落盘同源；
- `knownGaps`：当前真缺口（没有的能力不许靠猜用）；
- `guard`：来源闸 / token 查询串默认态 / 确认闸 flag。

`project.json` 带的是同一份能力的**轻量摘要**（不夹带 `argsSchema`），适合冷启动先看目录；
要逐键入参就调 `capabilities` 或读 `actions.json`。

回退分两档：组件/图层/画布用 `editor_undo` / `editor_redo`（走编辑器历史栈）；主题/API/视图/数据源与磁盘写只能用 `checkpoint_restore`。

`audit_read`（零入参或 `{ "limit": 1~500 }`）回读 append-only 审计账 `/canvas-ops` 与 `/mcp` 调用，
按新→旧给最近 100 条（默认），坏行跳过并计数；账只记 action/args/target/结果，**不记 token 与请求头**。
编辑器内 AI 工具调用暂不在这本账里，别把半本账说成全链路审计。

## 一、契约（怎么"读懂"）

1. **唯一操控通道**：经已闸门的 `canvas_ops` 动作面发起请求 / 接收回包：
   - 请求：`{ "action": "<动作名>", "args": { ... }, "requestId"?: "<追踪ID>" }`
   - 回包：`{ "ok": boolean, "data"?: unknown, "error"?: string }`
2. **边界纪律**：外部智能体**绝不**直连 Rust 命令或执行任意代码；只能走 `canvas_ops`。
   config 只接受组件 `defaultConfig ∪ configSchema[].key` 之内的键（越界键丢弃并上报）；
   `locked=true` 的组件拒绝被写/删；写动作会改变编辑器状态，请调用前确认意图。
3. **先取口径再写**：调写动作前，优先用读动作 `component_schema` / `field_types` / `component_catalog`
   取最新字段形状，不要凭记忆硬写。
4. **完整动作词表**：`actions.json`（每条含副作用、「是否禁进 plan 批处理」与入参形状），
   或 `openapi.json` 的 `components.schemas.CanvasOpsRequest.properties.action.enum`、`x-agent-actions`；
   人读全量版随工程落在 `idaqcraft/agent-api/COMPONENT_API.md`。条数现取 `actions.json.actions.length`，本说明不写死。

> **底座能力边界（重要）**：`component_*` / `layer_*` / `view_*` / `datasource_*` / `api_*` / `event_*` / `checkpoint_*` / `preview_*` / `app_*` 等通用组件画布动作，是从底座 desk-craft 继承的能力，**不是智能数采边缘网关的设计面**。本项目对外部 AI 承诺的设计面只有两块：网关编辑（`flow_*`）与空间大屏（`scene_*` / `studio_*` / `screen_*`）。

### 流程节点坐标的记忆规律（读 / 改 flows.json 必守）

`gateway/flows.json` 里节点的 `x` / `y` 是编辑器画布上的**布局坐标**，与节点功能、连线无关：

- 用户在画布上拖动节点，拖动结束时坐标即时写入流程定义并**记住**（坐标更新不进撤销栈，避免历史碎化），流程同时标记已修改；**保存到磁盘后**，重新打开工程或离开再回到编辑页，节点仍停在原处。
- 除非用户再次拖动或显式调整，坐标不再变化。外部 AI 读取、导出、发布流程时**必须原样保留 `x` / `y`，不得擅自重排、归一化或清零坐标**。
- 节点被约束在当前可视画布边界内、可紧贴边框；新增或调整节点时请让坐标落在可视范围内，避免编辑器中不可见。
- 画布的**缩放比例与平移位置**（视口）与网格间距等视图状态，统一落在工程目录的 `gateway/editor-config.json`，与 `flows.json` 同级、随工程走。这是黑盒成品下第三方 AI 读写画布视觉状态的唯一入口：
  - `config_get`（零参）：回读 `gateway/editor-config.json` 的 `{version, viewports, grid, ui}`；文件不存在时从编辑器真源现算，不让 AI 拿到空。
  - `config_set`（`{viewports?, grid?, ui?}`）：**部分更新**——读现有文件、合并、写回，未提供的字段保留原值；`viewports` 按容器 id 分键 `{x,y,zoom}`，`grid.gap` 为网格间距（0<gap≤200），`ui.minimapVisible` 控制右下角缩略图浮层开关。写后编辑器自动回灌画布（3 秒内）。
  - 该文件与编辑器**双向同步**：人工在编辑器调视图 → 保存时写文件；AI 直接改文件 → 编辑器 3 秒内回灌。第三方 AI 只需认准工作目录这一个文件，不要去猜数据库/源码里的隐藏状态。改前先 `config_get` 回读，只传要改的字段。

### 流程视觉分组（flows.json 内的逻辑子系统）

分组不是子流程：它**不封装接口、不产生实例**，只是同一视图内的逻辑分区，便于整组定位/拖动/启停。数据落在 `gateway/flows.json`：一条 `type:"group"` 节点记 `{id,z,x,y,w,h,name,style,nodes:[成员id]}`，成员节点用 `g:groupId` 归属，坐标仍是画布绝对坐标（Node-RED 兼容）。

- `flow_group_create`（`{nodeIds, name?, style?}`）：把同视图、同父组的节点成组；组框按成员自动包围。`nodeIds` 为空、跨视图或分属不同父组都会拒收。
- `flow_group_ungroup`（`{groupId}`）：解散，成员上提父组或取消 `g`，节点和连线保留。
- `flow_group_layout`（`{groupId}`）：组内网格重排，组框自动重算；不改连线与业务配置。
- `flow_group_disable`（`{groupId}`）：整组启停，`d` 传播到全部后代；再调一次按各节点原状恢复。
- `flow_group_lock`（`{groupId, locked}`）：软锁——只防误删/误解散/成员变更，不防拖动、改名、改色、整组启停与布局；状态写入 `flows.json` 的 group 节点。

编辑器侧对应右侧「分组」Tab（新建/定位/重命名/改色/加入所选/锁定/启停/布局/解散/删除）与右键菜单 `Ctrl+Shift+G` / `Ctrl+Shift+U`。组件画布的 `layer_add kind=group` 是**另一套东西**（只在图层面板组织、不渲染），不要与流程分组混用。

### 流程节点目录（`flow_catalog`）

节点库当前 **64 枚**（编号 1–64）：通用 9 / 功能 11 / 网络 13 / 数据源 11 / 序列 4 / 解析 6 / 存储 3 / 显示 7。数据源族不再是只有 query/write 两枚：**时序库写入、Redis 命令、文档库写入、库端订阅、对象存储写入、Modbus RTU、OPC UA、SNMP、Kafka 上报** 都已上架；显示族另补表格/网页/事件入口。外部 AI 用 `flow_catalog` 看 typeNo，`flow_add_node {typeNo}` 按编号建节点。

### 空间大屏（一份配置真源 + 一个通用桌面壳）

大屏节点 `idaq-spatial-screen` 只是流程末端的显示节点。存在两条互补的真源腿，别混用：

- **文件腿 `screen_*`**：工程目录 `gateway/screens/<id>.json`（清单 `index.json`）里是画布/组件/绑定/数据源/运行与发布参数的纯文本 profile，发布包也由它生成；host 编排读写盘。
- **库表副本 `studio_*`**：`screen_scenes` / `screen_categories` 只是 `gateway/screens` 文件库的**零回归镜像副本**（v26/27 迁入），不是设计器真源；`studio_*` 读写这张副本，冷启动无需窗口。

**设计器的真源是 `scenes` 表**（`scene_*` 冷启动 CRUD + `scene_patch` 改组件/视图/绑定/数据源），不是 `screen_scenes`。文件 profile 与发布包由 `screen_*` 管理；`studio_*` 只管镜像副本，AI 改副本不会改设计器，也不要拿它当主写面。

- `screen_list`（零参）：列出当前工程登记的大屏。
- `screen_get`（`{screenId}`）：回读完整 profile；改屏前必须先回读。
- `screen_set`（`{screenId, profile}`）：整份写入/新建，并同步 `index.json`；`screenId` 是路径真源，profile 里的 id 会被强制对齐。
- `screen_patch`（`{screenId, patch}`）：增量修改——对象递归合并、数组整体替换；AI 辅助设计时优先用它，避免整份覆盖误伤。
- `screen_preview`（`{screenId}`）：P0 结构化预览（画布尺寸/组件数/绑定数）；P1 接通用桌面壳像素预览，当前不伪装已截图。
- `screen_publish`（`{screenId}`）：只生成 `dist/screens/<id>/` 配置包、launcher 描述符与 `build-history.json` 镜像，**绝不调用 `cargo tauri build`**。桌面壳只编译一次，发布只换 profile。

`screenId` 由节点面板自动生成，格式 `SPS@<纯数字>`（生成后与项目/流程绑定，不可更改）；Agent API 侧只准字母/数字开头，含字母、数字、下划线、连字符、`@`（最长 64），杜绝路径穿越。发布产物里的资产路径一律相对工程根，换机器、换浏览器都不丢。

### 空间大屏镜像副本（库表冷启动腿 `studio_*`）

九枚动作由 Rust 直接读写 `screen_scenes` / `screen_categories` 镜像副本（**不是设计器真源**），不依赖设计器窗口；设计器真源请用 `scene_*` / `scene_patch`。

- 只读：`studio_overview`（全景+激活屏）、`studio_scene_list`（摘要）、`studio_scene_get`（整行+解析后 profile）、`studio_category_list`。
- 写入：`studio_scene_upsert`（整行覆盖，id 必须 `SPS@<纯数字>`，profileJson 必须合法 JSON 对象）、`studio_scene_set_active`、`studio_category_upsert`。
- 破坏性：`studio_scene_delete` / `studio_category_delete`，必须带 `confirm:true` 单独调用；DB 行删除不可撤销，且不自动同步文件 profile。

`workDir` 是工程隔离列，动作不替 AI 猜目录；不传时只读全部工程。所有 `studio_*` 都禁进 `plan_apply`。

**2026-12-14 插件库/图库已接入**：`studio_plugin_list/upsert/delete`、`studio_component_category_list/upsert/delete`、`studio_map_library_list/upsert/delete`、`studio_map_group_list/upsert/delete` 十二枚，直读写 v27 四张表（`component_plugins` / `component_categories` / `map_libraries` / `map_library_groups`），与界面 `get_all_component_plugins` 等 IPC 命令共用同一仓储；冷启动无窗口可用。

**仍有边界**：`data_sources` / `auth_config` / `user_settings` 仍走 compat 空默认；设计器场景真源编辑请用 `scene_patch`，不要把镜像副本 `studio_*` 当设计器主写面。

## 一·五、编号定位（typeNo：AI 直接报号就行）

两套编号都是**终身固定的类型编号**，写在锚点表里，不随注册顺序漂移，只增不改：

- **底座通用组件**（非本项目设计面）：`TYPE_NO_PINS`（`src/editor/typeNoPins.ts`，沿用参考项目编号）。机器可读在 `component-brief.json` 的 `components[].typeNo`、`component-api.json` 与运行期 `component_catalog` / `component_schema` / `overview.types`；组件管理卡片显示 `02 · 文本`。`component_add` / `component_schema` 都可传 `{typeNo}` 代替 `{type}`。
- **流程节点**：`FLOW_TYPE_NO_PINS`（`src/flowtypes/typeNoPins.ts`），**独立命名空间**，不要与底座组件编号混用。机器可读在 `flow_catalog` 的 `capabilities[].typeNo`，palette 行尾显示 `F03`。`flow_add_node` 可传 `{typeNo}` 代替 `{type}`。

用户说“02 号组件”或“F03 节点”时，先按上面的口径反查 type，再下笔；未知编号一律拒收，不许猜。

## 一·六、JSONata 表达式与函数手册（流程节点的取值/判据/改写语言）

网关流程里 debug 的取值、switch 的判据、change 的 set 值、inject 的表达式都走 **JSONata**。这套求值能力已超越 Node-RED 原生，外部 AI 写表达式前应按下面的口径核对，别凭空猜函数名。

- **函数全集（78 个，全部可用）**：机器可读在 `gateway-api.json` 的 `jsonataFunctions`（每条含 `name` / `args` / `category` / `desc` / `supported`），人读见 `GATEWAY-API.md` 的「JSONata 函数手册」章。构成：65 个 JSONata 标准函数（jsonata-core 内置）+ 4 个 Node-RED 自定义函数（`$env` / `$flowContext` / `$globalContext` / `$moment`，已用 Rust host function 同名原生实现，`$moment` 返回带 `format`/`add`/`toISOString` 等可链式方法的对象）+ **9 个数采网关专用函数（category=`数采网关`，本项目独有）**：`$tag` 读实时点位、`$setTag` 写点位、`$scale` 线性量程变换、`$clamp` 限幅、`$deadband` 变化死区、`$duration` 时长转毫秒、`$toNumber` 容错转换、`$setFlowContext` / `$setGlobalContext` 写上下文。手册与属性面板「编辑」按钮里的函数速查是同一份真源。
- **表达式试算（写完先验证）**：`flow_jsonata_eval {expression, msg?, flowId?}` —— Rust 就地应答、走引擎同一求值真源（不需要编辑器窗口），对给定 `msg` 求值返回结果；`flowId` 省略为 `default`，只影响 `$flowContext` / `$setFlowContext` 的隔离域。78 个函数全可用；注意 `$setTag` / `$setFlowContext` / `$setGlobalContext` 会写**进程内上下文（不落盘）**，试算时也会生效，这是有意的闭环能力，别当成纯只读。表达式含副作用时引擎有护栏（超时 2s / 栈深 2000 / 序列上限 10000），超限返回错误而非拖垮引擎。
- **取值语义**：表达式直接访问 `msg` 字段（如 `payload.temp`）；未命中返回空或 `null`，不静默当成 0。写表达式前优先用 `flow_jsonata_eval` 现验，别把「语法能写」当成「语义正确」。
- **非表达式类型的取值助手（属性面板）**：typed-input 选中 `env` / `flow` / `global` / `json` / `bin` / `date` / `msg` / `num` / `bool` 时，值框右侧有「值助手」按钮，点开按候选点选、不用盲填（字符串 `str` 无候选源、JSONata 用专属表达式编辑器）。候选全部来自引擎真源：`env` 走 `flowEngineEnvList()`、`flow`/`global` 走 `flowEngineContextList(scope, flowId)`、`date` 只列引擎支持的 `留空`/`ms`/`s`/`iso`、`bin` 走 Base64、`json` 走 `JSON.parse` 校验。这是 UI 辅助入口，AI 侧读同一真源用 `flow_context {scope, op:"list"}` 即可，无需新增动作。
- **运行时上下文读写**：`flow_context {scope, op, flowId?, key?, value?}` —— Rust 就地应答，scope 取 `global`/`flow`/`tag`/`env`，op 取 `list`/`set`/`delete`。这是上面那些上下文函数的**使用方式真源**：change 节点的 `set flow.x / global.x` 写入、`$setTag` 写点位、应用设置面板写 env，AI 也能用本动作查/写。`$env` 与 inject 的 `vt=env` 优先读 env 作用域、未命中回落系统环境变量。**注意**：所有写操作落进程内上下文（不落盘），重启应用后需重设；`inject vt=msg` / JSONata 对 msg 求值依赖画布节点「注入一次」按钮传入的消息（按当前 props 构造），源节点自身没有入站。

## 二、运行时调用（怎么"调得动"）

编辑器启动后，会在本机起一个**只绑 `127.0.0.1`** 的本地端点（不经过网络、不暴露给 LAN）。
默认地址：`http://127.0.0.1:18755/`。

| 路由 | 用途 |
| --- | --- |
| `POST /canvas-ops` | 执行一个 canvas_ops 动作（HTTP 原生接口，对应 OpenAPI 文档）。 |
| `POST /mcp` | MCP JSON-RPC 端点（initialize / tools/list / tools/call / ping），把动作全集暴露为 MCP tools；`tools/list` 每枚 tool 的 `inputSchema.properties.args` 就是 `actions.json.argsSchema` 那份形状（r66 起，不再是「见文档」占位）。 |
| `GET /health` | 存活探针（不依赖编辑器窗口是否打开）。 |
| `GET /openapi.json` | 返回本目录的 OpenAPI 文档。 |

> **前置条件**：必须有一个**打开且加载了场景的网关编辑或空间大屏设计窗口**在消费请求（与编辑器内置 AI 工具同一约束）。
> 没有窗口时 `/canvas-ops` 会回 `ok:false` 并提示先打开编辑器。

### 调用示例

**HTTP（Custom GPT Action / curl / 任意 HTTP 客户端）**

```bash
# 存活探针
curl http://127.0.0.1:18755/health

# 取组件目录（先挑件）
curl -s -X POST http://127.0.0.1:18755/canvas-ops \
  -H 'content-type: application/json' \
  -d '{"action":"component_catalog"}'

# 新增一个文本组件
curl -s -X POST http://127.0.0.1:18755/canvas-ops \
  -H 'content-type: application/json' \
  -d '{"action":"component_add","args":{"type":"text","name":"标题","transform":{"x":120,"y":80,"width":360,"height":48}}}'

# 批量把组件挪进目标图层（单件用 componentId，批量用 componentIds）
curl -s -X POST http://127.0.0.1:18755/canvas-ops \
  -H 'content-type: application/json' \
  -d '{"action":"component_move_to_layer","args":{"componentIds":["cp_xxx"],"layerId":"layer_xxx"}}'

# 给组件写件级样式（bp 可选 desktop/tablet/mobile，缺省 desktop；breakpoint 为同义别名）
curl -s -X POST http://127.0.0.1:18755/canvas-ops \
  -H 'content-type: application/json' \
  -d '{"action":"component_style_set","args":{"id":"cp_xxx","style":{"color":"#ff0000"},"bp":"desktop"}}'

# 通道落码：把当前场景组件按模块名归组，落进场景绑定的工作目录（idaqcraft/index.json + 业务块五件套）
# 与拖件自动落码同一执行体：同签名默认去重不二次打盘；force:true 强制重跑（写盘幂等、owned 块永不被覆盖）
curl -s -X POST http://127.0.0.1:18755/canvas-ops \
  -H 'content-type: application/json' \
  -d '{"action":"provision_package","args":{"force":true}}'
```

**MCP（Claude Desktop / Cursor / 任意 MCP 客户端）**
- 支持 **MCP-over-HTTP** 的客户端：直接把 `http://127.0.0.1:18755/mcp` 配置为 MCP Server URL。
- **Claude Desktop（stdio-only）**：用 idaq-craft 源码家目录的 `mcp-stdio-bridge.mjs` 起桥（工程目录里没有这枚），见下方配置。

### Claude Desktop 配置（stdio 桥）

`claude_desktop_config.json`：

```json
{
  "mcpServers": {
    "agent-api": {
      "command": "node",
      "args": ["/绝对路径/idaq-craft/agent-api/mcp-stdio-bridge.mjs"],  // 家目录桥，不在你的工程目录
      "env": {}
    }
  }
}
```

若本地端点设了 `DESKCRAFT_AGENT_TOKEN`，在 `env` 里加 `"DESKCRAFT_AGENT_TOKEN": "你的token"`（桥会自动带上 `Authorization: Bearer`）。
改完重启 Claude Desktop 即可在工具列表看到 `agent-api` 的工具（每枚动作一个；数量现取 `actions.json`，不要写死）。

## 三、安全模型

- **仅 127.0.0.1**：端点只监听本机回环地址，**绝不绑定 `0.0.0.0`**，因此不会暴露到局域网。
- **来源闸（默认开）**：`/canvas-ops`、`/mcp` 先校 `Host`（必须是 `127.0.0.1` / `localhost` /
  `[::1]`，端口为实际监听口或其顺延范围；显式白名单的反向代理域名除外），有 `Origin` 时必须是
  本机；`Sec-Fetch-Site: cross-site` 且无可用 `Origin` 直接拒。这是 DNS rebinding 的主防线，
  即使没配 token 也照挡。失败回 `403 WC_AGENT_FORBIDDEN` 并说明原因。
- **可选 token**：环境变量 `DESKCRAFT_AGENT_TOKEN` 非空时，`/canvas-ops` 与 `/mcp` 必须带
  `Authorization: Bearer <token>`；比较走恒定时间算法。`?token=` **默认关闭**（URL 会进历史/日志），
  仅当显式设 `DESKCRAFT_AGENT_ALLOW_TOKEN_QUERY=1` 才可用；`DESKCRAFT_AGENT_ALLOW_ANON=1`
  可显式降级为配了 token 也匿名（**不会**放宽来源闸）。`/health`、`/openapi.json` 始终公开。
- **破坏性动作确认闸**：`actions.json` 里 `destructive` / `confirmRequired` 为真的动作
  （含 `plan_apply` 中含破坏性子动作的批），必须带 `args.confirm=true` 才下发，否则
  `WC_GUARD_CONFIRM_REQUIRED` 终态错误，未执行任何操作。判据直接吃编译期 `ActionEntry`，无第二真源。
- **身份握手**：`GET /health` 回 `product` 与 `contractDigest`；必须与 `project.json` 的
  `contractDigest` 相同，否则说明连到同机别的服务或拿到过期契约，停止调用。
- **不改闸门语义**：所有请求仍过前端 `canvas_ops` 执行器闸门（键闸门 / 锁定拒写 / plan 批处理限制）。
  本地端点只是把"AI 工具调用"换成"网络调用"，**没有新增任何权限、没有直连 Rust 命令、没有代码执行**。

## 四、端口与配置（环境变量）

| 变量 | 默认 | 说明 |
| --- | --- | --- |
| `DESKCRAFT_AGENT_PORT` | `18755` | 本地端点端口；被占用时自动尝试 `+1 … +10`。 |
| `DESKCRAFT_AGENT_TOKEN` | 空（不鉴权） | 设了则要求 Bearer token。 |
| `DESKCRAFT_AGENT_ALLOW_ANON` | 关 | `1` / `true`：配了 token 也允许匿名；不放宽来源闸。 |
| `DESKCRAFT_AGENT_ALLOW_TOKEN_QUERY` | 关 | `1` / `true`：额外允许 `?token=`（URL 会留痕，尽量别开）。 |
| `DESKCRAFT_AGENT_EXTRA_HOSTS` | 空 | 逗号分隔的反代 hostname 白名单；跳过本机端口校验，默认空。 |

## 五、重新生成契约

```bash
npm run gen:api      # 只在智能数采边缘网关源码仓里跑；工程目录里没有这条命令
```

该命令会基于组件注册表**实时**重建家目录的 `COMPONENT_API.md` / `component-api.json` / `openapi.json` / `actions.json`，
因此与运行期编辑器的组件口径**零偏差**。生成器源码：`src/editor/apiSpec.ts`；
Rust 侧 `build.rs` 读取 `actions.json` 编译成 `&'static str` 常量（动作名零硬编码、零漂移）。

## 六、版本与一致性

- 家目录 `component-api.json` 的 `meta.specVersion` 标记说明书版本；`stats` 给出组件/分类/动作/字段类型计数。工程契约的指纹看 `actions.json.contractDigest` 与 `openapi.json.x-contract-digest`（两处应同值）。
- 契约测试会在「执行器新增/删除动作」或「`PLAN_FORBIDDEN` 禁用集变动」时让 CI 变红，
  确保本目录不会悄悄过期。
