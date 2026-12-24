# 组件接口与外部操控说明书

> spec 版本 **1.0.0** · 生成时间 2026-12-22T04:49:41.902Z · 生成器 src/editor/apiSpec.ts

本说明书描述从底座 desk-craft 继承的通用组件画布能力（属性设计/视图画布属性），供外部 AI 经已闸门的 canvas_ops 动作面操控。它不是智能数采边缘网关的设计面——本项目设计面是网关编辑（gateway-api.json）与空间大屏（studio-api.json）。机器可读（JSON）+ 人类可读（Markdown）同源生成。

**规模一览**：组件 136 个 · 分类 12 个 · 动作 138 个 · 字段类型 51 种 · 响应式断点 3 个。

## 一、调用约定（外部智能体必须遵守）

所有外部操控都通过已闸门的 `canvas_ops` 动作面进行。请求/回包形状：

```ts
// 请求
{
  "requestId": "string? — 调用方自生成的幂等/追踪 ID，原样回传",
  "action": "string — 动作名，必须 ∈ 下方动作词表",
  "args": "Record<string,unknown>? — 该动作的入参"
}
// 回包
{
  "requestId": "string? — 回传请求 ID",
  "ok": "boolean — 是否成功",
  "data": "unknown? — 成功时的返回体（读动作有内容，写动作多为确认）",
  "error": "string? — 失败时的错误码/描述"
}
```

- 外部智能体只能通过已闸门的 canvas_ops 动作面（CanvasOpsRequest{action,args}）操控组件与画布，绝不直接调用 Rust 命令或任意代码执行。
- 键闸门：config 只接受该组件 defaultConfig ∪ configSchema[].key 之内的键，越界键一律丢弃并在返回里如实上报（droppedKeys）。
- 值形状：transform 只认 x/y/width/height/rotation 且必须是有限数值；config 值必须是纯 JSON（深度 ≤ 12），函数/类实例/循环引用一律拒收。
- 锁定即拒写：locked=true 的组件，写与删都会被拒绝（这是用户明确表达过的“别动它”）。
- 批处理：把多步装配放进 plan_apply 的 ops[] 一次性原子提交（单批上限 500），便于“回读画布”复核；plan_apply 自身及 checkpoint_*/window_list/action_invoke/layer_remove 禁止进入批处理。
- 读动作（sideEffect=read，如 component_get / preview_snapshot / component_schema）无副作用，可自由探查；写动作会改变编辑器状态，请在调用前确认意图。
- 精确入参形状以运行期执行器闸门为准；调之前优先用 component_schema / field_types / component_catalog 取最新口径，不要凭记忆硬写。

### 出货链全流程（推荐顺序；每步动作都在本手册名册内）

| # | 阶段 | 动作 | 目标 |
| --- | --- | --- | --- |
| 1 | 定位现场 | `overview` / `component_catalog` | 先读概览与组件目录，知道有什么件、画布上有什么。 |
| 2 | 绑工作目录 | `workdir_bind` | 目录须已存在；绑定即把接入契约（agent-api 十四件套：网关编辑/空间大屏两套全量规格 + 底座组件目录 + 核心件）刷进 <目录>/idaqcraft/agent-api/。 |
| 3 | 长工程骨架 | `project_scaffold` | 完整 Tauri2 工程当场长出（建生不夺）；以回包 finalDir 为工程真身，场景自动改绑。 |
| 4 | 装配画面 | `plan_apply` / `component_add` / `layer_add` / `component_move_to_layer` / `component_align` / `component_update` / `component_style_set` | 批量装配优先 plan_apply；单件增改走各自动作（键闸/锁层拒写在 executor）。 |
| 5 | 对账能力 | `domain_manifest` | 现拉后端在册清单（静态块＋cb_ 组件块）；配联动前先对名字。 |
| 6 | 配联动与落码 | `event_bind` / `event_list` / `provision_package` | 事件页签写绑定（domainAction 形态见「联动契约」章）；落码腿把业务块写进工程。 |
| 7 | 先定义再绑定（全局数据源／接口） | `datasource_list` / `datasource_add` / `datasource_update` / `component_bind` | 取数与接口一律先在全局册里定义、再到组件属性里选：先 datasource_list 看池，缺就 datasource_add 命名登记（dataMode 词表见本表），再 component_bind 把某个属性绑到那条源的某个字段。**属性里不手打 URL**——私有 api 档是与全局源并存的第二真源，新搭的界面不要走它。事件「调用接口」同理：给源 datasource_update 带 apis[]（{id,name,path,method}）登记命名接口，绑定时 params.url 只写 api:<dsId>#<apiId> 引用（写侧对册、不在册当场拒；运行时展开见「联动契约·apiRef」章）。 |
| 8 | 试枪与回执判读 | `domain_dispatch` / `action_invoke` / `preview_snapshot` | dispatch 一枪看 DomainReceipt；码表判读全在「联动契约」章（含预览占位 BLOCK_PREVIEW_STUB）。 |
| 9 | 读回与续改 | `domain_packages_read` / `contract_sync` | 逐字节读回块原文再改业务；发现契约陈旧用 contract_sync 自助重刷。 |
| 10 | 构建装机（人的一步） | —（用户按钮） | 红线：构建/发布/装机始终是用户在智能数采边缘网关界面里的按钮。装机后同一通道 ID 跑真业务，产物不再回预览占位码。 |

## 二、动作词表（138 个）

> 契约指纹 `fnv1a-3ec28a67`：除生成时间外的契约载荷指纹。component-api.json／actions.json／openapi.json／component-brief.json 四处同值；与运行中二进制内嵌副本不一致的那一份，别用。

| 动作 | 分组 | 副作用 | 应答方 | 禁进批处理（单发可调） | 破坏性 | 需 confirm | 会动画布 | 入参键 | 用途 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `overview` | 会话/概览 | read | frontend | — | — | — | — |  | 返回当前编辑会话的概览（组件数、视图、主题、画布尺寸等），供智能体先定位全局。 |
| `window_list` | 会话/概览 | read | rust | ✅ | — | — | — |  | 列出当前可操控的窗口（由 Rust 侧应答，前端不处理）。 |
| `capabilities` | 会话/概览 | read | rust | ✅ | — | — | — |  | 完整能力自描述：逐动作用途/分组/副作用/护栏位/argsSchema，附 contractDigest、动作与组件计数、knownGaps 与来源/确认闸说明。由 Rust 就地应答，零入参、只读；外部 AI 冷启动先调它，不必猜有哪些能力。禁进 plan_apply。 |
| `editor_undo` | 会话/概览 | write | frontend | ✅ | — | — | ✅ |  | 退回编辑器历史栈上一格（零入参）。只覆盖组件/图层/画布；主题/API/视图/数据源与磁盘写不在撤销栈内，那些请用 checkpoint_restore。栈已到头时回终态错误，不谎称回退成功。禁进 plan_apply。 |
| `editor_redo` | 会话/概览 | write | frontend | ✅ | — | — | ✅ |  | 重做编辑器历史栈下一格（零入参）。覆盖范围与 editor_undo 相同；栈已到头时回终态错误。禁进 plan_apply。 |
| `audit_read` | 会话/概览 | read | rust | ✅ | — | — | — | { limit?: 1~500 } | 回读 Agent API 外部调用审计账（应用数据目录下 append-only JSONL）。args.limit 1~500，默认最近 100 条，按新→旧；坏行跳过并计数。只覆盖 HTTP /canvas-ops 与 MCP 调用，编辑器内 AI 工具调用不在本账。Rust 就地应答，禁进 plan_apply。 |
| `scene_create` | 场景/工程本体 | write | rust | ✅ | — | — | ✅ | { name, description?, categoryId? } | 冷启动建空白场景：Rust 直写 scenes 表，不依赖编辑器窗口（解决「外部 AI 只能接管已打开场景」这条真缺口）。必填 name，可选 description/categoryId；返回新 id 与落库时间。新场景无视图无组件，下一步 scene_open + view_add / canvas_set。禁进 plan_apply。 |
| `scene_read` | 场景/工程本体 | read | rust | ✅ | — | — | — | { sceneId?, detail?: list\|summary\|full } | 从SQLite 持久化真源读场景：不带 sceneId 列全部场景摘要；带 sceneId + detail=summary\|full 读视图/组件/画布/主题/API/数据源。无需编辑器窗口；编辑器若有未保存改动，以 scene_open 后 overview 为准。禁进 plan_apply。 |
| `scene_rename` | 场景/工程本体 | write | rust | ✅ | — | — | ✅ | { sceneId, name } | 改 scenes 表里场景名（Rust 直写，与界面重命名共用同一张表）。必填 {sceneId,name}；禁进 plan_apply。 |
| `scene_duplicate` | 场景/工程本体 | write | rust | ✅ | — | — | ✅ | { sceneId, name? } | 整行复制场景（含视图/组件/绑定/API/数据源），生成新 id 与新时间戳；工作目录绑定不自动继承，需另行 workdir_bind。必填 sceneId，可选新 name。禁进 plan_apply。 |
| `scene_delete` | 场景/工程本体 | write | rust | ✅ | ⚠️ | ✅ | ✅ | { sceneId, confirm: true } | 删除 scenes 表一行（DB 级不可逆，必须 confirm=true；磁盘工程目录不动，项目目录删除仍在用户按钮/废纸篓链上）。禁进 plan_apply。 |
| `api_book_list` | 接口/数据源 | read | frontend | ✅ | — | — | — | { includeSources? } | API Tab 同款只读接口册：列 dataSources[].apis[] 的命名端点、拼好的全量 URL 与 callApi 引用计数（覆盖所有视图的绑定与组件 apiUrl）。零入参；要增删改走 datasource_add/update/remove。禁进 plan_apply。 |
| `event_map` | 事件/定义 | read | frontend | ✅ | — | — | — | { componentId?, includeDefinitions? } | 事件 Tab 同款读视图：给 componentId 返回该组件触发/影响的绑定（组件级），不给则返回全局按触发源分组图谱（覆盖全部视图，不只活动视图）。includeDefinitions=true 时随图附带站点级事件定义。禁进 plan_apply。 |
| `event_definition_list` | 事件/定义 | read | frontend | ✅ | — | — | — | { includeRefs? } | 列出站点级事件定义及每条的全站引用计数。定义属当前应用，不跨应用；绑定只按 id 引用。禁进 plan_apply。 |
| `event_definition_add` | 事件/定义 | write | frontend | ✅ | — | — | ✅ | { definition } | 新增站点级事件定义（必填 name；可选 triggerSource/sourceEvent/targetAction/params/条件/节流防抖/三种触发配置/动作序列）。state 触发源两端未实现，当场拒绝。禁进 plan_apply。 |
| `event_definition_update` | 事件/定义 | write | frontend | ✅ | — | — | ✅ | { id, definition? } | 局部修改站点级事件定义；只影响之后的新绑定，既有绑定保留创建时副本。禁进 plan_apply。 |
| `event_definition_remove` | 事件/定义 | write | frontend | ✅ | ⚠️ | ✅ | ✅ | { id, confirm?: true } | 删除站点级事件定义；仍被任何视图的绑定引用时，必须 confirm=true 才执行，否则终态拒绝并列出引用位置。禁进 plan_apply。 |
| `event_definition_refs` | 事件/定义 | read | frontend | ✅ | — | — | — | { definitionId?, bindingId? } | 定义↔绑定关联查询（全站，不只看活动视图）：给 definitionId 反查引用，给 bindingId 正查定义，都不给返回全量关联。禁进 plan_apply。 |
| `flow_catalog` | 网关流程 | read | frontend | ✅ | — | — | — |  | 能力组件目录六族全量自描述（含 configSchema、默认配置、端口数、全局配置节点）。外部 AI 编排流程前先调它，别猜 type 和字段名。只读。 |
| `flow_list` | 网关流程 | read | frontend | ✅ | — | — | — |  | 列出全部视图的流程概况：活动视图、每视图实例节点/配置节点数、全局配置节点数。只读。 |
| `flow_group_lock` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { groupId, locked } | 软锁分组：只防误删/误解散/成员变更，不防拖动、改名、改色、整组启停与布局。锁定状态写进 flows.json 的 group 节点，成品黑盒下第三方 AI 可读写。 |
| `screen_list` | 空间大屏 | read | orchestrated | ✅ | — | — | — |  | 列出绑定工程目录 gateway/screens/index.json 中的全部大屏。只读；黑盒成品下 AI 据此发现可编辑的屏幕。 |
| `screen_get` | 空间大屏 | read | orchestrated | ✅ | — | — | — | { screenId } | 回读 gateway/screens/<id>.json 完整 profile（画布/图层/组件/绑定/数据源/运行与发布参数）。改屏前必须先回读，禁止凭记忆下笔。 |
| `screen_set` | 空间大屏 | write | orchestrated | ✅ | — | — | — | { screenId, profile } | 整份写入/新建屏幕 profile，并同步登记 index.json。id 以 screenId 为准；未提供的字段由 normalize 回落默认。host 编排写盘，禁进装配批。 |
| `screen_patch` | 空间大屏 | write | orchestrated | ✅ | — | — | — | { screenId, patch } | 增量修改屏幕 profile：对象递归合并、数组整体替换，id 不可改写。AI 辅助设计大屏时优先用本动作，避免整份覆盖误伤。 |
| `screen_preview` | 空间大屏 | read | orchestrated | ✅ | — | — | — | { screenId } | P0 结构化预览：回读 profile 并给画布尺寸与组件/绑定计数。P1 接通用桌面壳像素预览；当前绝不假装已截到真实大屏。 |
| `screen_publish` | 空间大屏 | write | orchestrated | ✅ | — | — | — | { screenId } | 发布大屏：只生成 dist/screens/<id>/ 配置包、launcher 描述符与 build-history 镜像，绝不调用 cargo tauri build。桌面壳只编译一次。 |
| `studio_overview` | 空间大屏设计器 | read | rust | ✅ | — | — | — | { workDir? } | 冷启动读大屏设计器概览：screen_scenes / screen_categories 计数、激活场景与全部场景摘要。Rust 直读 SQLite，无需打开设计器；可选 workDir 过滤。禁进 plan_apply。 |
| `studio_scene_list` | 空间大屏设计器 | read | rust | ✅ | — | — | — | { workDir? } | 列出大屏场景摘要（id/name/workDir/category/status/isActive/profileBytes），不含完整 profileJson。Rust 直读 screen_scenes 表；要全文用 studio_scene_get。禁进 plan_apply。 |
| `studio_scene_get` | 空间大屏设计器 | read | rust | ✅ | — | — | — | { id } | 按 id 回读大屏场景整行（含 profileJson）并附解析后的 profile 对象；改屏前必须先回读，禁止凭记忆下笔。id 必须是 SPS@<纯数字>。禁进 plan_apply。 |
| `studio_scene_upsert` | 空间大屏设计器 | write | rust | ✅ | — | — | — | { scene } | 整行写入/覆盖大屏场景（Rust 直写 screen_scenes，与界面 screen_scene_upsert 同表同列）。必填完整 scene 对象；profileJson 必须是 JSON 对象字符串，id 必须 SPS@<纯数字>。库记录落盘后如需文件镜像另调 screen_set。禁进 plan_apply。 |
| `studio_scene_set_active` | 空间大屏设计器 | write | rust | ✅ | — | — | — | { id, workDir } | 设置工程内激活大屏；同 workDir 其余行 isActive 归零。必填 { id, workDir }，落点不替 AI 猜。禁进 plan_apply。 |
| `studio_scene_delete` | 空间大屏设计器 | write | rust | ✅ | ⚠️ | ✅ | — | { id, confirm:true } | 删除 screen_scenes 中的一行（DB 级不可逆）。必须带 confirm:true 单独调用；不级联文件 profile，也不进 plan_apply。 |
| `studio_category_list` | 空间大屏设计器 | read | rust | ✅ | — | — | — | { workDir? } | 列出 screen_categories 分组（可按 workDir 过滤）。Rust 直读，冷启动可用；禁进 plan_apply。 |
| `studio_category_upsert` | 空间大屏设计器 | write | rust | ✅ | — | — | — | { category } | 写入/覆盖大屏分组（Rust 直写 screen_categories，与界面 screen_category_upsert 同表）。必填完整 category 对象；id/name/workDir 不得为空。禁进 plan_apply。 |
| `scene_patch` | 场景编辑 | write | frontend | ✅ | — | — | — | { sceneId, patch } | 冷启动直接改 scenes 表真源：patch 白名单只接受 name/description/status/categoryId 与 layers/bindings/variables/layout/editorComponents/editorLayers/canvasConfig/globalComponents/views/activeViewId/viewportSyncRules/tags/thumbnail/metadata/dataSources/theme/apiConfig；未知键一律拒收。改前必须 scene_read {sceneId,detail:'full'} 回读；视图与 activeViewId 必须自洽；落的是设计器真源，不是 screen_scenes 镜像。禁进 plan_apply。 |
| `studio_category_delete` | 空间大屏设计器 | write | rust | ✅ | ⚠️ | ✅ | — | { id, confirm:true } | 删除大屏分组（DB 级不可逆，必带 confirm:true；场景行不会自动迁移）。禁进 plan_apply。 |
| `studio_plugin_list` | 空间大屏设计器 | read | frontend | ✅ | — | — | — |  | 列出组件插件记录（component_plugins）；冷启动无窗口可用。禁进 plan_apply。 |
| `studio_plugin_upsert` | 空间大屏设计器 | write | rust | ✅ | — | — | — | { plugin } | 写入/覆盖组件插件（v27 component_plugins，与界面 IPC 同表）。禁进 plan_apply。 |
| `studio_plugin_delete` | 空间大屏设计器 | write | rust | ✅ | ⚠️ | ✅ | — | { id, confirm:true } | 删除组件插件（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。 |
| `studio_component_category_list` | 空间大屏设计器 | read | frontend | ✅ | — | — | — |  | 列出组件分类（component_categories）。禁进 plan_apply。 |
| `studio_component_category_upsert` | 空间大屏设计器 | write | rust | ✅ | — | — | — | { category } | 写入/覆盖组件分类（component_categories）。禁进 plan_apply。 |
| `studio_component_category_delete` | 空间大屏设计器 | write | rust | ✅ | ⚠️ | ✅ | — | { id, confirm:true } | 删除组件分类（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。 |
| `studio_map_library_list` | 空间大屏设计器 | read | frontend | ✅ | — | — | — | { mapType? } | 列出图库（map_libraries），可选 mapType 过滤。禁进 plan_apply。 |
| `studio_map_library_upsert` | 空间大屏设计器 | write | rust | ✅ | — | — | — | { library } | 写入/覆盖图库记录（map_libraries，与界面 IPC 同表）。禁进 plan_apply。 |
| `studio_map_library_delete` | 空间大屏设计器 | write | rust | ✅ | ⚠️ | ✅ | — | { id, confirm:true } | 删除图库记录（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。 |
| `studio_map_group_list` | 空间大屏设计器 | read | frontend | ✅ | — | — | — |  | 列出图库分组（map_library_groups）。禁进 plan_apply。 |
| `studio_map_group_upsert` | 空间大屏设计器 | write | rust | ✅ | — | — | — | { group } | 写入/覆盖图库分组（map_library_groups）。禁进 plan_apply。 |
| `studio_map_group_delete` | 空间大屏设计器 | write | rust | ✅ | ⚠️ | ✅ | — | { id, confirm:true } | 删除图库分组（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。 |
| `studio_component_catalog` | 空间大屏设计器 | read | frontend | ✅ | — | — | — |  | 冷启动读大屏组件目录（component-brief.json.screenComponents ← SCREEN_COMPONENT_CATALOG）：type/typeNo/分类/默认尺寸/可配键；大屏 typeNo 是独立命名空间。免开设计器；禁进 plan_apply。 |
| `flow_get` | 网关流程 | read | frontend | ✅ | — | — | — | { viewId? } | 读指定视图（缺省活动视图）的 FlowNodeDef[] 全量：id/type/z/坐标/wires/configSchema 字段原样返回。外部 AI 改流程前必须先回读，禁止凭记忆下笔。 |
| `flow_add_node` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { type?, typeNo?, viewId?, x?, y?, config? } | 按能力 type 或 typeNo 在流程视图新增节点（流程节点编号是独立命名空间，先 flow_catalog 反查）：配置键按 configSchema 白名单裁决，越界键丢弃并回 droppedKeys；wires 按输出端口数初始化为空。写流程 IR，禁进 plan_apply。 |
| `flow_update_node` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { id, patch } | 更新流程节点：仅接受 name/x/y/wires 与该 type 的 configSchema 键，其余丢弃并点名；先 flow_get 再提交，避免整包覆盖丢字段。写流程 IR，禁进 plan_apply。 |
| `flow_remove_node` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { id } | 删除流程节点，并同步清掉所有指向它的 wires（不留悬空线）。写流程 IR，禁进 plan_apply。 |
| `flow_connect` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { source, target, output? } | 把 source 的指定输出端口连到 target；重复连线不追加。两端必须存在。写流程 IR，禁进 plan_apply。 |
| `flow_disconnect` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { source, target, output? } | 断开 source 指定输出端口到 target 的连线；端口保留空数组（不改其他端口）。写流程 IR，禁进 plan_apply。 |
| `flow_validate` | 网关流程 | read | orchestrated | ✅ | — | — | — |  | 把当前流程交给 Rust Flow Engine 做结构闸（id/type/wires/subflow/配置节点不可路由），返回逐条 defects 与 valid。host 编排异步 invoke，禁进 plan_apply。 |
| `flow_deploy` | 网关流程 | write | orchestrated | ✅ | — | — | — | { viewId? } | 把当前流程部署为 Rust Tokio 任务图：配置变更只重启对应节点、连线变更走共享路由表热更新。未实现的协议节点透传+告警，不假装采集成功。host 编排，禁进 plan_apply。 |
| `gateway_build_runtime` | 网关流程 | write | orchestrated | ✅ | — | — | — | { target? } | 编译网关运行时：在当前场景绑定的网关工程跑 cargo build --release --manifest-path backend/Cargo.toml，产出可脱离桌面壳、独立部署到边缘/云端的守护进程二进制。与 Node-RED 的 JS 解释执行相反，每个网关是一个编译出的独立进程，工程内每个流程再启一个独立引擎实例互不串台。target 为可选交叉编译目标 triple（每平台各编一次，需 rustup target add）。host 编排，禁进 plan_apply。 |
| `gateway_runtime_start` | 网关流程 | write | orchestrated | ✅ | — | — | — | { binaryPath?, projectDir? } | 启动编译出的独立网关守护进程（axum 服务，监听 127.0.0.1:8084）：进程由宿主持有 Child 句柄，宿主退出/点停时回收，重复启动幂等。与编译、debug 面板「独立进程」数据源构成编译→启动→调试闭环。binaryPath 省略时从当前场景绑定工程解析产物。host 编排，禁进 plan_apply。 |
| `gateway_runtime_stop` | 网关流程 | write | orchestrated | ✅ | — | — | — |  | 停止独立网关守护进程：kill 并回收宿主持有的子进程句柄，未启动返回 false。与 gateway_runtime_start 成对，用户按钮，AI 不代点发布类动作时遵守。host 编排，禁进 plan_apply。 |
| `gateway_runtime_status` | 网关流程 | read | orchestrated | ✅ | — | — | — |  | 查询独立网关守护进程子进程是否存活（try_wait，已退出顺手回收句柄）：这是进程级状态，不等于 8084 HTTP 控制面就绪；后者由调试面板在线点或 /health 探测判定。host 编排，禁进 plan_apply。 |
| `github_config_read` | 网关流程 | read | orchestrated | ✅ | — | — | — |  | 读当前网关的 GitHub 发布配置（仓库 owner/repo、分支、Actions 开关、tag 发布开关）与双通道产物约定：测试版=push/PR 的 artifact（名带 TEST-<run号>），正式版=v* tag 的 Release（tag 名即版本），产物拉到工程根 releases/<通道>/<版本>/。第三方 AI 冷启动先调它，知道这个网关绑了哪个仓库、配置从哪读、产物怎么分。只读、不改任何东西。host 编排，禁进 plan_apply。 |
| `github_artifacts_list` | 网关流程 | read | orchestrated | ✅ | — | — | — | { channel? } | 列出 GitHub Actions 双通道可拉取产物（只读元数据、不下载文件）：channel=test 列最近成功 push/PR run 的 artifact（名带 TEST-，下载需 token）；channel=release 列最近 Release 的 assets（公开库免 token）。按版本+平台分组回包，每个产物带 id/平台/大小/时间/来源，供 github_artifacts_pull 按版本或 id 拉取。token 由前端本机注入，第三方 AI 不接触。host 编排，禁进 plan_apply。 |
| `github_artifacts_pull` | 网关流程 | write | orchestrated | ✅ | — | — | — | { channel, version, ids? } | 把指定版本产物从 GitHub 拉到工程根 releases/<channel>/<version>/<platform>/ 集中管理：下载→解两层包（GitHub 把 tar.gz 又包成 zip）→写 manifest.json 去重（已拉过跳过）。ids 省略＝拉该版本全部平台产物。token 由前端从本机 localStorage 注入（第三方 AI 不传也不接触），测试版 artifact 要求本机有 token（GitHub 硬限制），正式版 Release 公开库可免。拉取是用户按钮动作，AI 不代点构建/发布类动作的红线不变；本动作只取回已编译产物，不触发编译。host 编排，禁进 plan_apply。 |
| `flow_probe` | 网关流程 | write | orchestrated | ✅ | — | — | — | { nodeId, flowId?, payload? } | 联通探针：向指定节点投一条测试消息并回读该节点进出样本（最近 20 条），用于验证采集→解析→显示链路是否真通。host 编排，禁进 plan_apply。 |
| `flow_monitor` | 网关流程 | read | orchestrated | ✅ | — | — | — | { viewId?, cursor?, source?, nodeId? } | 回读运行观测：默认只返回 to 命中当前视图 idaq-ui-* 显示节点的画面样本（画面按 wires 绑定）；source=capture 时回读 debug 节点捕获的调试消息（可按 nodeId 过滤），与调试面板同源。host 编排，禁进 plan_apply。 |
| `flow_export` | 网关流程 | read | frontend | ✅ | — | — | — |  | 导出当前全部流程为网关工程落盘候选（gateway/flows.json，Flow JSON 与编辑器 store 同一份数据契约）。只算不写：真正落盘走发布链路统一冲突预检。前端同步只读，禁进 plan_apply。 |
| `flow_exported_read` | 网关流程 | read | orchestrated | ✅ | — | — | — |  | 回读网关工程盘上 gateway/flows.json（编辑器发布写入的流程镜像），供 AI 校对编辑器真源与工程镜像一致。host 编排读盘，禁进 plan_apply。 |
| `config_get` | 网关流程 | read | orchestrated | ✅ | — | — | — |  | 回读网关工程盘上 gateway/editor-config.json（视口缩放/平移、网格间距、右下角缩略图开关）。成品黑盒下第三方 AI 据此理解画布视觉状态；host 编排读盘，禁进 plan_apply。 |
| `config_set` | 网关流程 | write | orchestrated | ✅ | — | — | ✅ | { viewports, grid, ui } | 写入 gateway/editor-config.json（视口 viewports 按容器 id 分键、grid.gap、ui.minimapVisible），未提供的字段保留原值；写后编辑器自动回灌画布。host 编排写盘，禁进 plan_apply。 |
| `flow_group_create` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { nodeIds, name?, style? } | 把同一视图、同一父组的节点打成一个视觉分组（视图内逻辑子系统，不封装接口、不同于子流程）。写入 flows.json 的 group 节点与子节点 g 归属；组框自动包围，整组可拖、可停。 |
| `flow_group_ungroup` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { groupId } | 解散分组：子节点上提父组或取消 g，节点与连线本身保留。 |
| `flow_group_layout` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { groupId } | 把组内节点按网格重排，组框按实测尺寸自动重算；不改变连线与业务配置。 |
| `flow_group_disable` | 网关流程 | write | frontend | ✅ | — | — | ✅ | { groupId } | 整组启停：d 属性传播到全部后代节点，再调一次按各节点原状恢复。用于临时停用一整块业务逻辑。 |
| `component_schema` | 组件查询 | read | frontend | — | — | — | — | { type?, typeNo? } | 取某个组件类型的完整属性 schema（configSchema 全量）；可传 type 或 typeNo（终身固定的类型编号，见 component_catalog / component-brief.json）。 |
| `component_list` | 组件查询 | read | frontend | — | — | — | — | { type?, layerId?, limit?, offset?, includeConfig? } | 列出画布上当前所有组件（type / id / name / layerId / transform 摘要）；可按 type/layerId 过滤，limit·offset 分页，includeConfig=true 才回 config 全量。 |
| `component_get` | 组件查询 | read | frontend | — | — | — | — | { id } | 取某个组件的完整实例（config + transform + style + 绑定）。 |
| `component_catalog` | 组件查询 | read | frontend | — | — | — | — | { categories?, query?, category?, limit?, offset?, fields? } | 轻量组件目录（一行一组件：类型/中文名/分类/默认尺寸/可写键分档），用于先挑件。categories:true 走聚合分支（只回分类计数）；fields:true 才逐个回可写键分档。 |
| `field_types` | 组件查询 | read | frontend | — | — | — | — | { kind? } | 返回所有字段类型的档位说明（标量/JSON/结构化/运行时/动作/标识符），即本说明书的「字段类型说明」段；给 kind 只回那一档。 |
| `layer_tree` | 视图结构 | read | frontend | — | — | — | — | { layerId?, includeComponents? } | 读取图层树（含分组、可见/锁定/不透明度/背景），外部智能体据此理解画布层次。layerId＝子树模式（此时不报孤层）；includeComponents:false 只回层树省上下文。 |
| `component_add` | 组件写 | write | frontend | — | — | — | ✅ | { type?, typeNo?, name?, transform?:{x,y,width,height,rotation}, config?, layerId?, parentId? } | 在画布上新增一个组件（按 type 或 typeNo 取 defaultConfig 初始化；typeNo 是终身固定的类型编号，外部报“02 号组件”时用它定位）。 |
| `component_update` | 组件写 | write | frontend | — | — | — | ✅ | { id, config?, transform?, name?, visible?, locked?, zIndex? } | 修改组件：config（经键闸门过滤）、transform、name、visible、locked 等。锁定的组件拒绝写。 |
| `component_remove` | 组件写 | write | frontend | — | — | — | ✅ | { id } | 删除一个组件。锁定的组件拒绝删。 |
| `component_move_to_layer` | 组件写 | write | frontend | — | — | — | ✅ | { componentId?, componentIds?, layerId } | 把组件移动到另一个图层：单件给 componentId，批量给 componentIds:[…]（两种形态二选一，整批零副作用预检）。 |
| `component_align` | 组件写 | write | frontend | — | — | — | ✅ | { componentIds[], align?, distribute?, equalSize?, sizeRef?, gap? } | 批量几何操作：等宽 / 等间距 / 一排对齐（最多 100 个）。align/distribute/equalSize 至少给一个；r13 改口——原写的 edge 从来不存在，gap 一直在消费但此前没写。 |
| `component_style_set` | 组件写 | write | frontend | — | — | — | ✅ | { id, style, bp?, breakpoint? } | 设置组件级样式（覆盖 config 之外的件级 style 层）。 |
| `component_bind` | 组件写 | write | frontend | — | — | — | ✅ | { id, sourceId, field, targetProperty, type?, binding?, bindingId? } | 建立组件数据绑定（值/样式/可见性/动作 四种绑定类型）。 |
| `component_unbind` | 组件写 | write | frontend | — | — | — | ✅ | { id, bindingId?, targetProperty?, type? } | 解除组件的数据绑定（写与解必须分开，避免留下删不掉的绑定）。 |
| `canvas_get` | 画布/主题 | read | frontend | — | — | — | — |  | 读取画布配置（背景类型/颜色/渐变/尺寸等）。 |
| `canvas_set` | 画布/主题 | write | frontend | — | — | — | ✅ | { canvas?, width?, height?, minHeight?, background?, padding?, fontFamily?, maxWidth?, metadata?, fitMode? } | 设置画布配置（背景、尺寸等）。canvas:{…} 包与平铺两种形态二选一；给了包再看包外同级键＝不生效（r13 起会被点名）。 |
| `theme_get` | 画布/主题 | read | frontend | — | — | — | — |  | 读取当前主题。 |
| `theme_set` | 画布/主题 | write | frontend | — | — | — | ✅ | { theme?, scheme?, full?, brand?, surface?, text?, shape?, type? } | 切换主题（light / dark 等）。theme:{…} 包或平铺分组令牌二选一；scheme/full 只在平铺整包替换时受理（r13 铺平）。 |
| `checkpoint_save` | 检查点 | write | orchestrated | ✅ | — | — | — | { label? } | 保存检查点（写 DB，由 host 编排，执行器只登记词表）。label 缺省「AI 主动存版」。 |
| `checkpoint_list` | 检查点 | read | orchestrated | ✅ | — | — | — | { limit? } | 列出已有检查点（读 DB）。limit 缺省 20，非数字回落 20。 |
| `checkpoint_restore` | 检查点 | write | orchestrated | ✅ | ⚠️ | — | ✅ | { id } | 恢复某个检查点（写 DB）。 |
| `view_list` | 视图 | read | frontend | — | — | — | — |  | 列出发布目标下的所有视图（页面）。 |
| `view_add` | 视图 | write | frontend | — | — | — | ✅ | { name } | 新增一个视图（页面）。 |
| `view_remove` | 视图 | write | frontend | — | — | — | ✅ | { viewId } | 删除一个视图。 |
| `view_switch` | 视图 | write | frontend | — | — | — | ✅ | { viewId } | 切换当前正在编辑的视图。 |
| `view_rename` | 视图 | write | frontend | — | — | — | ✅ | { viewId, name } | 重命名一个视图。 |
| `view_set_path` | 视图 | write | frontend | — | — | — | ✅ | { viewId, path } | 设置视图的路由路径。 |
| `api_get` | 接口/数据源 | read | frontend | — | — | — | — |  | 读取全局接口配置。 |
| `api_set` | 接口/数据源 | write | frontend | — | — | — | ✅ | { api?, baseUrl?, authEnabled?, defaultHeaders?, timeout?, siteMode?, loadingFeedback? } | 设置全局接口配置。api:{…} 包或平铺六键二选一，越界键逐枚点名（r13 铺平）。 |
| `datasource_list` | 接口/数据源 | read | frontend | — | — | — | — |  | 列出数据源（模式词表真源＝dataMode：static 静态 / api 接口 / tauri-command 本地命令；原写的 WebSocket/数据库两档从来不存在）。 |
| `datasource_add` | 接口/数据源 | write | frontend | — | — | — | ✅ | { dataSource?, name, dataMode?, staticData?, apiUrl?, apiPath?, apiMethod?, apiBody?, apiHeaders?, apiParams?, authEnabled?, enabled?, description?, commandName?, commandArgs?, commandInterval?, commandDataPath?, apis? } | 新增一个数据源。dataSource:{…} 包或平铺二选一；原文档的 sourceType 从来不存在，模式键是 dataMode（r13 铺平）。r61 起第三档 dataMode=tauri-command：commandName＝网关壳·命令区**已配出**的命令名（成员校验，没配出当场拒零落库）＋commandArgs（invoke 参数 JSON 对象）＋commandInterval（秒，0=启动拉一次）＋commandDataPath（回话 JSON 的点路径）；词表外 dataMode 当场拒不降级。 |
| `datasource_update` | 接口/数据源 | write | frontend | — | — | — | ✅ | { id, dataSource?, name?, dataMode?, staticData?, apiUrl?, apiPath?, apiMethod?, apiBody?, apiHeaders?, apiParams?, authEnabled?, enabled?, description?, commandName?, commandArgs?, commandInterval?, commandDataPath?, apis? } | 修改一个数据源。补丁形态二选一：id + 平铺字段，或 id + dataSource:{…} 包（r13 铺平）。r61：终态切到 tauri-command 且 commandName 非已配命令＝当场拒零改动；名还空＝照收但回包当场警告（同 api 无地址半成品口径）。 |
| `datasource_remove` | 接口/数据源 | write | frontend | — | — | — | ✅ | { id } | 删除一个数据源。 |
| `plan_apply` | 计划 | write | frontend | ✅ | — | — | ✅ | { ops: CanvasOpsRequest[], atomic? } | 原子地批量应用一组动作（单批上限 500）；用于把“搭建一座页面”所需的多步装配一次性提交，便于回读复核。atomic:false 一直是真开关——任一失败不回滚、尽力应用（r13 补录）。 |
| `event_actions_doc` | 事件 | read | frontend | — | — | — | — | { componentType? } | 返回事件系统文档：可用事件、组件动作、绑定字段含义。给 componentType 只回该类型的事件表（不给回全局默认表）。 |
| `event_list` | 事件 | read | frontend | — | — | — | — |  | 列出当前所有事件绑定。 |
| `event_bind` | 事件 | write | frontend | — | — | — | ✅ | { binding?, definitionId?, sourceComponentId, sourceEvent?, targetKind?, targetComponentId?, targetAction, params?, condition?, actions?, enabled?, throttle?, debounce?, triggerSource?, dataTrigger?, thresholdTrigger?, timerTrigger? } | 绑定一个事件到动作（支持动作序列、节流/防抖、触发源扩展：交互/数据/阈值/定时/状态）。binding:{…} 包或平铺二选一；enabled/throttle/debounce/dataTrigger/thresholdTrigger/timerTrigger 一直在消费（r13 铺平）。绑定形态（r15 对齐面板真源）：targetKind:"native"＝桌面原生动作，目标不是组件 ⇒ 不给 targetComponentId，targetAction 取词表里带 permission 的那批；缺省/null＝画布组件动作，必须给 targetComponentId。sourceEvent 的可用集＝getEventsForComponent(源件类型, 触发源) 那份表（右栏下拉、本闸门、event_actions_doc 三处同源）；r16 起交互族含**桌面动作结果事件**，r26／r33／r35／r36／r37 起该族有六条："deskcraft:saveFile"＝本组件触发的存盘动作执行完（用户取消也触发，靠载荷 canceled 分辨），载荷字段 path/canceled/via/error/source；"deskcraft:notify"＝本组件触发的系统通知投递完（授权被拒／原生抛错／浏览器降级都各有 via，见 NATIVE_RESULT_EVENTS 描述），载荷字段 title/body/via/permission（仅成功分支）/source；"deskcraft:copyText"＝本组件触发的「复制到剪贴板」交出去那一下完了（params.text 为空串时产物不执行也不派发），载荷字段 text/via/source（via＝tauri／native-error／web-fallback／web-denied／web-unavailable）；"deskcraft:pasteText"＝本组件触发的「读取剪贴板内容」执行完（**零入参、无「不执行」这一支**，读不到也派发，靠载荷 empty 分辨空与失败），载荷字段 text/empty/via/error/source（via 取值同 copyText 那五条）；"deskcraft:setSize"＝本组件触发的「调整桌面窗口尺寸」执行完（宽高非正整数＝bad-params 不执行照样派发；label 取不到＝不执行也不派发），载荷字段 label/width/height/via/error/source（via＝tauri／native-error／web-unavailable／bad-params）；"deskcraft:maximizeWindow"＝本组件触发的「最大化桌面窗口」执行完（**无数值载荷**，最大化只有一个态；label 取不到＝不执行也不派发），载荷字段 label/via/error/source（via＝tauri／native-error／web-unavailable）；六族的 source＝触发本次结果的组件 id，产物与编辑态都按它过滤，别件的同类结果不会串进来；下游件参数里写 {{path}}／{{title}} 等占位符即可取用。r53 起另有一个**动态结果事件族**：targetAction:"invokeCommand" 调网关自有 Rust 命令（commandName＝网关壳 · 命令区已配出的命令名，args＝可选 JSON 实参对象；r57 起自配命令的参数表在网关壳 · 命令区配出，形参名＝args 的键，必传键缺位＝Rust 侧反序列化报错如实进 err，实现前调用桩如实 Err("not-implemented")、不拿空串假装成功），执行完派发 "deskcraft:command:<命令名>"，载荷字段 command/ok/result/err/via/source（ok＝Rust 侧 Ok 返回；result＝Ok 值字符串原样、其余 JSON 序列化；via＝tauri／native-error／web-unavailable／bad-params）；r55 起写入闸做**成员校验**：commandName 与 deskcraft:command:<名> 都只能指向网关壳 · 命令区已配出的命令（面板下拉只列这批，闸门不比面板松；绑没配出的命令当场拒、零落库）。该族事件名按 deskcraft:command:<已配命令名> 形态给，命令名不许自己发明。r58 起另有**动态流帧事件族** "deskcraft:stream:<命令名>"：词表标了 stream 的流式自带命令（判据现算＝builtinCommands.ts，当前仅 dc_scan_text_file）执行期间每收到一帧 tauri::ipc::Channel 回话就派发一次，载荷字段 command/text/via(tauri)/source；命令收束仍走 deskcraft:command:<命令名> 那一条。通道形参（词表 channelParam）由产物 executor 注入，args 里手写同名键＝bad-params 不执行；成员校验同判（指向非流式命令/没配出的命令＝当场拒、零落库）。r63 起另有**总线广播动作对**与**动态总线订阅事件族**：targetAction:\"emit\"（permission core:event:allow-emit）params{eventName 必填, payload 可选 JSON}、targetAction:\"emitTo\"（core:event:allow-emit-to）params{targetLabel 必填, eventName 必填, payload 可选}＝向 Tauri 事件总线（core:event 的 Rust 事件系统）广播／按窗口定点广播，非桌面如实 web-unavailable 不假发、ACL 拒 warn 原文；广播事件名形态＝字母数字开头、字符集 [A-Za-z0-9._:/-]、≤80、禁 deskcraft: 前缀（保留位）。订阅侧 sourceEvent 按 \"deskcraft:bus:<广播名>\" 形态给，成员校验＝本网关已配 emit/emitTo 用到的事件名现算集（面板只列这批，闸门不比面板松）；产物订阅桥收到后派发 DOM 帧，载荷字段 name/via(tauri)/payload（字符串原样、其余 JSON 序列化），**不按 detail.source 过滤**（广播发出方本来可是别件/别窗，结果事件的解耦判式在此语义不成立）；订阅腿所在窗口的 core:event:allow-listen 随绑定自动进能力区。其余 6 条静态原生动作的结果事件**尚未进表**（给了会被拒＝缺口 v 余量在册，余量逐条名单由 assembleMatrix 现算尺点名）。 |
| `event_update` | 事件 | write | frontend | — | — | — | ✅ | { id, binding?, definitionId?, sourceComponentId?, sourceEvent?, targetKind?, targetComponentId?, targetAction?, params?, condition?, actions?, enabled?, throttle?, debounce?, triggerSource?, dataTrigger?, thresholdTrigger?, timerTrigger? } | 修改一条事件绑定。绑定标识是 id 不是 bindingId（r13 改口）；补丁形态二选一：id+平铺，或 id+binding:{…} 包。targetKind 与 event_bind 同口径（r15）："native"＝桌面原生动作（无组件目标），null＝退回组件形态。 |
| `event_unbind` | 事件 | write | frontend | — | — | — | ✅ | { id } | 解除一条事件绑定。 |
| `scene_list` | 场景 | read | frontend | — | — | — | — |  | 列出发布目标下的场景（项目快照）。 |
| `scene_open` | 场景 | write | orchestrated | — | — | — | — | { sceneId } | 打开一个场景到编辑器。 |
| `asset_import` | 资源 | write | orchestrated | — | — | — | — | { paths, siteId? } | 导入资源（图片/媒体等到发布目标媒体库）。 |
| `action_invoke` | 运行期 | write | orchestrated | ✅ | — | — | — | { componentId, action, params? } | 运行期直调组件动作（如强喷/强停/播放），由事件引擎执行；不在批处理里发射副作用。 |
| `layer_add` | 图层写 | write | frontend | — | — | — | ✅ | { kind?, name?, parentId?, color?, order? } | 新增一个图层或分组。 |
| `layer_update` | 图层写 | write | frontend | — | — | — | ✅ | { layerId, name?, visible?, locked?, opacity?, color? } | 修改图层属性（名称/可见/锁定/不透明度/颜色）。r65 纠正：background 是执行器显式拒收的死键（executor.ts:245-250,1933-1935），原文案写「背景」＝谎报；type/order 只回警告不落笔（换型不行，移位用 layer_move）。 |
| `layer_move` | 图层写 | write | frontend | — | — | — | ✅ | { layerId, parentId?, order? } | 调整图层顺序（order）或换父级（parentId 传 null/空串＝移到根；r13 补录 parentId）。 |
| `layer_remove` | 图层写 | write | frontend | ✅ | ⚠️ | — | ✅ | { layerId, confirm? } | 删除图层（连带删除其下组件，破坏性动作，禁止批处理）。层里有组件时必须 confirm:true 才落刀（r13 补录）。 |
| `preview_snapshot` | 视觉回读 | read | frontend | — | — | — | — |  | 结构化画布快照（组件树 + 几何 + 关键样式），让智能体“看”自己搭出的结构；只读、无副作用。 |
| `preview_screenshot` | 视觉回读 | read | frontend | — | — | — | — |  | 像素级截图（视觉模型用）；非视觉模型时退化为 preview_snapshot 结构化文本。只读、无副作用。 |
| `app_get` | 网关壳 | read | orchestrated | — | — | — | — |  | 读当前场景的网关壳草稿（与右栏「网关壳」页签回显同一来源 draftFromApp）。只读、无副作用。 |
| `app_update` | 网关壳 | write | orchestrated | — | — | — | — | { draft?, identifier?, productName?, tech?, windows?, capabilities?, commands?, bundle?, singleInstance? } | 写网关壳：与面板「应用」按钮同一物化（appFromDraft＋画布原生件权限并集）、同一校验（validateApp）、同一持久化口；写前自动检查点。发布/构建仍是用户按钮。两种形态二选一：draft:{…} 包，或把 draft 字段整份平铺在 args 顶层。 |
| `provision_package` | 通道/业务块 | write | orchestrated | — | ⚠️ | — | — | { force? } | 通道落码：把当前场景的组件按模块名归组，落进**场景绑定的工作目录**的 idaqcraft/index.json + idaqcraft/packages/<模块>/ 五件套（与拖件自动落码同一执行体、同一内核）。入参 {force?: true}：同签名默认去重不二次打盘，force 强制重跑（写盘幂等）。未绑目录回 WORKDIR_UNBOUND，取不出模块名的件数照实报——失败是人话，不是异常。落点不接受外部指定。本动作吃的就是该场景的全量组件表，故同时是**删块事务**：本轮不再出现、且总账记着是本场景生的、用户区没写过业务、且已过防抖窗口的块，整目录进**废纸篓**（不是 rm，可恢复），逐笔在回包 trashed/reclaimHeld/reclaimKept 里点名——写过业务的块永不回收。 |
| `domain_packages_read` | 出货链/工程本体 | read | orchestrated | — | — | — | — | { slug?, withContent?, maxBytes? } | 读回场景工作目录里的业务块：把 idaqcraft/packages/<模块>/ 五件套（mod.rs/handler.rs/service.rs/model.rs/CONTRACT.md）**逐字节原文**取回来，附每块通道 ID 与字节数。这是「AI 写完块 → 读回自己写了什么 → 再改业务」闭环里的读腿：只读零变更，与发布装配读的是同一个采集口（collect_domain_packages）。默认给正文；全量正文超出字节预算时本轮自动退化为清单（回执 overBudget 明说，不会静默截半截）。未绑目录回 WC_SHIP_NO_WORKDIR，读不动的块在 skipped 里点名。 |
| `workdir_bind` | 出货链/工程本体 | write | orchestrated | — | ⚠️ | — | — | { dir } | 把当前场景绑到一个工作目录：写 metadata.workDir（与右栏「代码工程」窗同一条持久化腿、同一个键，读侧一律经 sceneWorkDirOf）。这是出货链唯一能改落点的入口，且只改**绑哪个容器根**——盘上真身仍由 Rust ensure_scaffold_root 判（容器根＋项目名 ⇒ <容器根>/<项目名>/；src-tauri 在场 ⇒ 就地接管不套娃）。dir 必须是**已存在**的绝对路径（存在性现查 Rust scaffold_relocate_scan.dirExists），不存在回 WC_SHIP_NO_DIR：AI 不能凭空造路径，也不替用户猜家目录。解绑（清空目录）不走这枚动作——空 dir 一律拒收，要解绑请在右栏窗里做。 |
| `project_scaffold` | 出货链/工程本体 | write | orchestrated | — | ⚠️ | — | — |  | 在场景绑定的工作目录长出**完整 Tauri 2 工程骨架**：渲染两件套（generateProjectScaffold + composeDesktopArtifacts）与构建/发布逐字节同源，落盘走「建生不夺」——已存在文件永不覆盖、跳过并点名，幂等重跑＝全 skipped。回包带 finalDir（工程真身）并在落点从容器根收敛进子目录时自动把场景改绑真身，同时带 scaffoldAudit 的缺陷清单（跑不通类缺陷不再只活在日志里）。零入参：落点不接受外部指定。骨架之外还有业务块要落，接着调 provision_package。 |
| `project_relocate` | 出货链/工程本体 | write | orchestrated | ✅ | ⚠️ | ✅ | — | { confirm } | 把摊平在容器根下的工程条目搬进 <容器根>/<项目名>/（r55 前的老布局治具）。判据与执行都在 Rust：decide_relocate 判该不该搬，scaffold_relocate_project 用 rename **移动而非删除**，内容零改动；清单外用户文件一根不碰，目标重名记 failed 绝不覆盖。破坏性动作：必须 {confirm:true} 且禁进 plan_apply 批量清单（批量卡说不出会搬走哪些条目）。搬完自动把场景改绑 finalDir。先扫后搬：needs=false 时本轮零变更并给出 reason。 |
| `project_reinitialize` | 出货链/工程本体 | write | orchestrated | ✅ | ⚠️ | ✅ | — | { confirm } | 工程**重新初始化**（做偏了要推倒重来时用）：三重保险一步不少——① 撞车文件先备份进 idaqcraft/.backup/<ts>/；② 旧骨架经统一回收口移进**废纸篓**（不是 rm，可从废纸篓恢复），移废失败的文件记 failed 且绝不重写；③ 用首建同一条腿铺全新骨架。业务块（idaqcraft/packages/）与骨架文件集之外的用户文件一概不碰。破坏性动作：必须 {confirm:true} 且禁进 plan_apply。回包逐项点名 backedUp/trashed/failed/written/skipped 与 finalDir。 |
| `domain_manifest` | 通道/业务块 | read | orchestrated | — | — | — | — |  | 能力自报现拉：modules=静态业务块在册清单（含动作词表与人话名），blocks=逐组件块账（cb_* 保留位，业务没写诚实回 BLOCK_NOT_IMPLEMENTED）。这是「组件如何跟后端联动」的活名册——外部 AI 绑上通道前先拉这份，别凭记忆造模块名。只读、无副作用。 |
| `linkage_audit` | 通道/业务块 | read | orchestrated | — | — | — | — |  | 整场联通体检四账并呈（回灌刀 2026-11-26）：stats 五数（件/已落码/未落码/孤儿/在册态）＋ lists 三清单（未落码含落败原因原文、未实装点名 packages/<slug>/、孤儿绑定逐条带修法）＋ provision 六态灯 ＋ receipts 回执账按码计数。第三方 AI 接手业务前**先取这份再动工**：红的先修，绿的才碰。只读、零入参；口径与右栏联动页签/模型图窗同一张嘴（deriveGraphStats/deriveGraphLists 纯函数，零第二真源）。 |
| `domain_dispatch` | 通道/业务块 | write | orchestrated | ✅ | ⚠️ | — | — | { module, action, sceneId?, componentId?, signal?, payload? } | 真打业务一枪：按信封六键（module/action/sceneId/componentId/signal/payload，形与产品 DomainEnvelope camelCase 一字不差）派发到产品唯一门面。回执原样转（DomainReceipt：ok/data/errorCode/errorMsg），**业务失败不是传输失败**——本层 ok=true 只代表进了门面拿到回执。码语义在「联动契约」章：预览进程对已落码块回 BLOCK_PREVIEW_STUB 占位（构建装机后真跑）、块在位没写业务回 BLOCK_NOT_IMPLEMENTED、真没这块回 DOMAIN_MODULE_UNKNOWN。有真副作用：禁进 plan_apply，必须单独调用。 |
| `contract_sync` | 出货链/工程本体 | write | orchestrated | ✅ | ⚠️ | — | — |  | 把接入契约十四件套（网关编辑与空间大屏两套设计面全量 JSON+手册+brief、底座组件目录与核心件）重新刷进场景交接目录的 idaqcraft/agent-api/（内容与当前运行二进制逐字节同源——外部 AI 发现契约指纹/时间戳陈旧时自助重刷，不用等人点交接窗）。零入参：落点只认场景绑定（resolveHandoffDir 唯一真源），不接受外部指定。写的是契约目录，不碰工程源码与用户文件；禁进 plan_apply。 |
| `flow_jsonata_eval` | 网关流程 | read | rust | — | — | — | — | { expression, msg?, flowId? } | JSONata 表达式试算：对给定 msg 求值并返回结果（Rust 就地应答、引擎同一真源）。78 个函数全可用——65 个 JSONata 标准 + 4 个 Node-RED 自定义（$env/$flowContext/$globalContext/$moment）+ 9 个数采专用（$tag/$setTag/$scale/$clamp/$deadband/$duration/$toNumber/$setFlowContext/$setGlobalContext）。$set* 类会写进程内上下文（不落盘），恰好需要时可用。外部 AI 写表达式前可调此验证。 |
| `flow_context` | 网关流程 | write | rust | — | — | — | ✅ | { scope, op, flowId?, key?, value? } | 运行时上下文读写：scope=global/flow/tag/env，op=list/set/delete（Rust 就地应答，走引擎 context 真源）。让外部 AI 能查/写 flow/global 上下文与环境变量——inject 的 vt=flow/global/env 与 JSONata 的 $flowContext/$globalContext/$env/$tag 都读这里。set 落进程内（不落盘，重启需重设）。 |

**副作用说明**：`read` = 只读无副作用；`write` = 会改变编辑器状态；`none` = 纯元信息。

**核心动作入参提示**：
- `audit_read`：{ limit?: 1~500 }
- `scene_create`：{ name, description?, categoryId? }
- `scene_read`：{ sceneId?, detail?: list\|summary\|full }
- `scene_rename`：{ sceneId, name }
- `scene_duplicate`：{ sceneId, name? }
- `scene_delete`：{ sceneId, confirm: true }
- `api_book_list`：{ includeSources? }
- `event_map`：{ componentId?, includeDefinitions? }
- `event_definition_list`：{ includeRefs? }
- `event_definition_add`：{ definition }
- `event_definition_update`：{ id, definition? }
- `event_definition_remove`：{ id, confirm?: true }
- `event_definition_refs`：{ definitionId?, bindingId? }
- `flow_group_lock`：{ groupId, locked }
  ```json
{
  "groupId": "grp_xxx",
  "locked": true
}
  ```
- `screen_get`：{ screenId }
  ```json
{
  "screenId": "warehouse-3d"
}
  ```
- `screen_set`：{ screenId, profile }
  ```json
{
  "screenId": "warehouse-3d",
  "profile": {
    "name": "仓储大屏",
    "canvas": {
      "width": 1920,
      "height": 1080
    }
  }
}
  ```
- `screen_patch`：{ screenId, patch }
  ```json
{
  "screenId": "warehouse-3d",
  "patch": {
    "components": [
      {
        "id": "temp",
        "type": "value-card",
        "x": 80,
        "y": 80,
        "w": 4,
        "h": 2
      }
    ]
  }
}
  ```
- `screen_preview`：{ screenId }
  ```json
{
  "screenId": "warehouse-3d"
}
  ```
- `screen_publish`：{ screenId }
  ```json
{
  "screenId": "warehouse-3d"
}
  ```
- `studio_overview`：{ workDir? }
- `studio_scene_list`：{ workDir? }
- `studio_scene_get`：{ id }
- `studio_scene_upsert`：{ scene }
- `studio_scene_set_active`：{ id, workDir }
- `studio_scene_delete`：{ id, confirm:true }
- `studio_category_list`：{ workDir? }
- `studio_category_upsert`：{ category }
- `scene_patch`：{ sceneId, patch }
- `studio_category_delete`：{ id, confirm:true }
- `studio_plugin_upsert`：{ plugin }
- `studio_plugin_delete`：{ id, confirm:true }
- `studio_component_category_upsert`：{ category }
- `studio_component_category_delete`：{ id, confirm:true }
- `studio_map_library_list`：{ mapType? }
- `studio_map_library_upsert`：{ library }
- `studio_map_library_delete`：{ id, confirm:true }
- `studio_map_group_upsert`：{ group }
- `studio_map_group_delete`：{ id, confirm:true }
- `flow_get`：{ viewId? }
- `flow_add_node`：{ type?, typeNo?, viewId?, x?, y?, config? }
- `flow_update_node`：{ id, patch }
- `flow_remove_node`：{ id }
- `flow_connect`：{ source, target, output? }
- `flow_disconnect`：{ source, target, output? }
- `flow_deploy`：{ viewId? }
- `gateway_build_runtime`：{ target? }
- `gateway_runtime_start`：{ binaryPath?, projectDir? }
- `github_artifacts_list`：{ channel? }
- `github_artifacts_pull`：{ channel, version, ids? }
- `flow_probe`：{ nodeId, flowId?, payload? }
- `flow_monitor`：{ viewId?, cursor?, source?, nodeId? }
- `config_set`：{ viewports, grid, ui }
  ```json
{
  "grid": {
    "gap": 20
  },
  "ui": {
    "minimapVisible": true
  }
}
  ```
- `flow_group_create`：{ nodeIds, name?, style? }
  ```json
{
  "nodeIds": [
    "n1",
    "n2"
  ],
  "name": "采集区"
}
  ```
- `flow_group_ungroup`：{ groupId }
  ```json
{
  "groupId": "grp_xxx"
}
  ```
- `flow_group_layout`：{ groupId }
  ```json
{
  "groupId": "grp_xxx"
}
  ```
- `flow_group_disable`：{ groupId }
  ```json
{
  "groupId": "grp_xxx"
}
  ```
- `component_schema`：{ type?, typeNo? }
- `component_list`：{ type?, layerId?, limit?, offset?, includeConfig? }
- `component_get`：{ id }
- `component_catalog`：{ categories?, query?, category?, limit?, offset?, fields? }
- `field_types`：{ kind? }
- `layer_tree`：{ layerId?, includeComponents? }
- `component_add`：{ type?, typeNo?, name?, transform?:{x,y,width,height,rotation}, config?, layerId?, parentId? }
  ```json
{
  "type": "text",
  "name": "标题文本",
  "transform": {
    "x": 120,
    "y": 80,
    "width": 360,
    "height": 48
  }
}
  ```
- `component_update`：{ id, config?, transform?, name?, visible?, locked?, zIndex? }
  ```json
{
  "id": "comp_xxx",
  "config": {
    "text": "新文案"
  },
  "transform": {
    "width": 320
  }
}
  ```
- `component_remove`：{ id }
- `component_move_to_layer`：{ componentId?, componentIds?, layerId }
- `component_align`：{ componentIds[], align?, distribute?, equalSize?, sizeRef?, gap? }
- `component_style_set`：{ id, style, bp?, breakpoint? }
- `component_bind`：{ id, sourceId, field, targetProperty, type?, binding?, bindingId? }
- `component_unbind`：{ id, bindingId?, targetProperty?, type? }
- `canvas_set`：{ canvas?, width?, height?, minHeight?, background?, padding?, fontFamily?, maxWidth?, metadata?, fitMode? }
- `theme_set`：{ theme?, scheme?, full?, brand?, surface?, text?, shape?, type? }
- `checkpoint_save`：{ label? }
- `checkpoint_list`：{ limit? }
- `checkpoint_restore`：{ id }
- `view_add`：{ name }
- `view_remove`：{ viewId }
- `view_switch`：{ viewId }
- `view_rename`：{ viewId, name }
- `view_set_path`：{ viewId, path }
- `api_set`：{ api?, baseUrl?, authEnabled?, defaultHeaders?, timeout?, siteMode?, loadingFeedback? }
- `datasource_add`：{ dataSource?, name, dataMode?, staticData?, apiUrl?, apiPath?, apiMethod?, apiBody?, apiHeaders?, apiParams?, authEnabled?, enabled?, description?, commandName?, commandArgs?, commandInterval?, commandDataPath?, apis? }
- `datasource_update`：{ id, dataSource?, name?, dataMode?, staticData?, apiUrl?, apiPath?, apiMethod?, apiBody?, apiHeaders?, apiParams?, authEnabled?, enabled?, description?, commandName?, commandArgs?, commandInterval?, commandDataPath?, apis? }
- `datasource_remove`：{ id }
- `plan_apply`：{ ops: CanvasOpsRequest[], atomic? }
- `event_actions_doc`：{ componentType? }
- `event_bind`：{ binding?, definitionId?, sourceComponentId, sourceEvent?, targetKind?, targetComponentId?, targetAction, params?, condition?, actions?, enabled?, throttle?, debounce?, triggerSource?, dataTrigger?, thresholdTrigger?, timerTrigger? }
- `event_update`：{ id, binding?, definitionId?, sourceComponentId?, sourceEvent?, targetKind?, targetComponentId?, targetAction?, params?, condition?, actions?, enabled?, throttle?, debounce?, triggerSource?, dataTrigger?, thresholdTrigger?, timerTrigger? }
- `event_unbind`：{ id }
- `scene_open`：{ sceneId }
- `asset_import`：{ paths, siteId? }
- `action_invoke`：{ componentId, action, params? }
- `layer_add`：{ kind?, name?, parentId?, color?, order? }
- `layer_update`：{ layerId, name?, visible?, locked?, opacity?, color? }
- `layer_move`：{ layerId, parentId?, order? }
- `layer_remove`：{ layerId, confirm? }
- `app_update`：{ draft?, identifier?, productName?, tech?, windows?, capabilities?, commands?, bundle?, singleInstance? }
- `provision_package`：{ force? }
- `domain_packages_read`：{ slug?, withContent?, maxBytes? }
- `workdir_bind`：{ dir }
- `project_relocate`：{ confirm }
- `project_reinitialize`：{ confirm }
- `domain_dispatch`：{ module, action, sceneId?, componentId?, signal?, payload? }
- `flow_jsonata_eval`：{ expression, msg?, flowId? }
- `flow_context`：{ scope, op, flowId?, key?, value? }

## 三、联动契约（组件 ⇄ 后端业务块）

组件信号 → 前端总线(__deskBus) → 动作注册表(__deskActions) → domain_dispatch 门面 → 业务块 handler → DomainReceipt 回执 → 组件侧可见反馈（预览/产物右上角回执条同一份码）。本章把每一环的名字、形状、失败码全部写明白。

### 门面（三条路同一个心）

| 路 | 说明 |
| --- | --- |
| `invoke` | domain_dispatch(env) — Tauri 命令，编辑器/预览窗与产物 App 同名同形 |
| `previewBridge` | POST /__idaqcraft/domain — 预览窗无 invoke 时的 HTTP 桥，转手同一个 dispatch_envelope，不解释业务 |
| `selfReport` | domain_manifest() — 能力自报：registry 静态块 ∧ blocks 组件块账并表（动作域同名动作即此） |

### 请求信封 DomainEnvelope（六键，camelCase 线形）

| 字段 | 类型 / 说明 |
| --- | --- |
| `sceneId` | string — 场景身份证（信封强制携带，后端按此记账） |
| `componentId` | string — 组件身份证：哪个件发的，全程可追 |
| `signal` | string — 触发信号名（线上有名：onClick/onDblClick/onMouseEnter/onMouseLeave…；逐组件词表见 component-brief 的 signals，与建腿建块同源） |
| `module` | string — 目标模块名（通道 ID 的模块段；规则见 channelIds） |
| `action` | string — 目标动作名（模块内唯一） |
| `payload` | unknown(JSON) — 业务入参，门面不解释、块自己裁决 |

### 回执 DomainReceipt

| 字段 | 类型 / 说明 |
| --- | --- |
| `ok` | boolean — 业务成败在此表达，**不用 IPC reject**（reject 只留给『门都进不去』级故障） |
| `data` | unknown(JSON) — 成功载荷（块自己定形状，CONTRACT.md 有约定） |
| `errorCode` | string — 失败码（下表全量）；成功时为空串 |
| `errorMsg` | string — 人话失败原因（带块名/动作名，可直接上屏） |

### 回执码表（全量；由锁与 Rust/生成器源码双向同集，漂了生成即红）

| 码 | 人话含义与下一步 |
| --- | --- |
| `DOMAIN_MODULE_UNKNOWN` | 查无此模块：注册表没有、且不在册别名账上（＝真没这块；产物侧多为块没进 packages/ 或改名后的旧绑定）。 |
| `DOMAIN_ACTION_UNKNOWN` | 模块在、动作不在：该模块 ACTION 名册没有这个名字（先 domain_manifest 现拉对名字）。 |
| `BLOCK_NOT_IMPLEMENTED` | 块在位、业务未写：骨架的诚实回执——真逻辑写进该块 service 后就变成真回执。 |
| `BLOCK_PREVIEW_STUB` | 预览占位：块已落码在册（idaqcraft/packages/ 有真身），但预览进程不编译工程包——回路全通，真业务要构建/发布装机后执行。产物（装机 App）里同一通道 ID 不会再回这条。 |
| `DEMO_ALWAYS_FAILS` | 示例块 demo.fail 故意永远失败的示范错码（反馈链路的活体测试枪）。 |
| `BLOCK_PREVIEW_NO_ANSWER` | 回读桥没回话：预览窗未开、或出流注入的 bridge.js 未加载、或 6s 内没抢到任务。语义是「**看不见**」，与「看到空 DOM」严格分家——后者会原样回 ok:true + nodes:[]。别把这条读成页面是空的。 |
| `BLOCK_READBACK_QUEUE_FULL` | 回读任务队列已满（硬上限 16），本轮直接拒、不排队。降低并发或先领走积压任务再试。 |
| `BLOCK_BAD_KIND` | 回读 kind 只认 dom \| computed，收到别的即这条；属调用方形参错误，不是产品故障。 |
| `DOMAIN_BRIDGE_BAD_REQUEST` | 预览同源桥收到的正文不是合法 JSON（或缺 module/action）：桥按 400 回 {ok:false,error}。属调用方拼包错误，不是业务失败——业务失败的码在回执里，不在 HTTP 层。 |

### 通道 ID 与模块命名规则

- **shape**：通道 ID = <模块>.<信号>（如 wen_ben.onMouseLeave）；绑定 params 里的 moduleName/actionName 就是这两段。
- **slugRule**：业务块模块名＝组件人话名的清洗 slug（中文名自动转拼音；取不出＝纯符号/生僻字，画布件级红标点名）；落码在 <工作目录>/idaqcraft/packages/<slug>/（五件套+CONTRACT.md），构建时逐字节进产物 src-tauri/src/packages/ 并注册。
- **reservedRule**：cb_<组件id压平小写>：每个非纯布局组件的保留块位（预览侧常驻在册，业务没写回 BLOCK_NOT_IMPLEMENTED）；纯布局组件（容器/栅格/分栏/间距/分割线）不落块、无通道。
- **eventNames**：块收结果的总线事件名形如 deskcraft:<slug>:<signal>（Rust evt_name 唯一生成；非法标识符位经 sig_ident 清洗，撞号后缀 _2）。
- **addressing**：产物与预览打的是**同一个通道 ID**；差别只在回执：产物＝真业务/未写，预览＝占位/未写。判读以码表为准。

- **layoutOnly**：纯布局组件（注册表 layoutOnly 旗标）信号词表恒空：不落块、无通道、不可作为源；但仍是动作**目标**（可被显示/隐藏/改属性）。

## 四、视图画布数据模型（属性设计）

### SceneComponent

| 字段 | 类型 / 说明 |
| --- | --- |
| `id` | string — 组件实例唯一 ID |
| `type` | string — 组件类型，必须 ∈ components[] 的 type |
| `name` | string — 显示名 |
| `transform` | { x, y, width, height, rotation, scale:{x,y} } — 几何与定位 |
| `layerId` | string — 所属图层 ID |
| `zIndex` | number — 层内叠放次序 |
| `locked` | boolean — 锁定后拒绝被写/删 |
| `visible` | boolean — 是否可见 |
| `config` | Record<string,unknown> — 组件属性（键集 ⊆ 该组件 configSchema + defaultConfig） |
| `style` | Record<string,unknown>? — 组件级样式（覆盖层） |
| `responsiveOverrides` | { tablet?, mobile? }? — 响应式断点覆盖（仅存与桌面不同的 transform/style） |
| `bindings` | DataBinding[]? — 数据绑定 |
| `events` | EventBinding[]? — 事件绑定 |
| `children` | string[]? — 容器类组件子组件 ID 列表 |
| `parentId` | string \| null — 父组件 ID |
| `metadata` | Record<string,unknown>? — 增量元信息（如反推 provenance） |

### Transform

| 字段 | 类型 / 说明 |
| --- | --- |
| `x` | number |
| `y` | number |
| `width` | number |
| `height` | number |
| `rotation` | number — 角度 |
| `scale` | { x: number, y: number } |

### ComponentCapabilities

| 字段 | 类型 / 说明 |
| --- | --- |
| `resizable` | boolean |
| `rotatable` | boolean |
| `draggable` | boolean |
| `connectable` | boolean |
| `embeddable` | boolean |

### EventBinding

| 字段 | 类型 / 说明 |
| --- | --- |
| `id` | string |
| `sourceComponentId` | string — 触发方组件 |
| `sourceEvent` | string — 事件名（如 onClick） |
| `targetComponentId` | string — 接收方组件 |
| `targetAction` | string — 动作名 |
| `targetKind` | 'native'\|'component'\|null? — 目标形态（native＝原生动作；component＝打组件动作；null/缺＝无目标形态） |
| `params` | Record<string,unknown>? — 动作参数（支持 {{value}} 占位符）。业务联动形态 targetAction='domainAction' 时 params={moduleName, action, payload?, sceneId?, componentId?}，语义见「联动契约」章；另有 callApi/sequence 形态 |
| `condition` | string? — 触发条件表达式 |
| `actions` | EventActionStep[]? — 动作序列（优先于单动作路径） |
| `enabled` | boolean? — 是否启用（默认 true） |
| `throttle` | number? — 节流间隔 ms |
| `debounce` | number? — 防抖延迟 ms |
| `triggerSource` | 'interaction'\|'data'\|'threshold'\|'timer'\|'state'? — 触发源（默认 interaction） |
| `dataTrigger` | DataTriggerConfig? — 数据变化触发配置 |
| `thresholdTrigger` | ThresholdTriggerConfig? — 阈值触发配置 |
| `timerTrigger` | TimerTriggerConfig? — 定时触发配置 |

### DataBinding

| 字段 | 类型 / 说明 |
| --- | --- |
| `id` | string |
| `sourceId` | string — 数据源/组件 ID |
| `field` | string — 监听字段路径 |
| `targetProperty` | string — 绑定到目标组件的属性 |
| `transform` | string? — 转换表达式 |
| `type` | 'value'\|'style'\|'visibility'\|'action' — 绑定类型 |

### DataSchema

| 字段 | 类型 / 说明 |
| --- | --- |
| `sourceType` | 'static'\|'api'\|'tauri-command' — 取数模式（模式键已铺平为 dataMode，r13 账；'websocket'/'database' 两档任何版本的执行器都不存在，勿传） |
| `staticData` | unknown? — 静态数据 |
| `apiConfig` | { url, method, headers?, body?, refreshInterval? }? — 接口配置（dataMode='api'） |
| `tauriCommand` | string? — 取数命令名（dataMode='tauri-command'） |
| `transform` | string? — 数据转换表达式 |

### LayerNode

| 字段 | 类型 / 说明 |
| --- | --- |
| `id` | string |
| `name` | string |
| `type` | 'layer'\|'group' |
| `visible` | boolean |
| `locked` | boolean |
| `opacity` | number — 0~1 |
| `blendMode` | string? |
| `parentId` | string \| null |
| `children` | string[] — 子节点 ID |
| `order` | number |
| `expanded` | boolean |
| `color` | string? |
| `isDefault` | boolean? |
| `isBackground` | boolean? |
| `background` | CanvasBackground? |

### CanvasBackground

| 字段 | 类型 / 说明 |
| --- | --- |
| `type` | 'solid'\|'gradient'\|'image'\|'video' |
| `color` | string |
| `gradient` | { direction, colors:[string,string] } |
| `imageUrl` | string |
| `imageFit` | 'cover'\|'contain'\|'fill'\|'none' |
| `videoUrl` | string |
| `videoAutoplay` | boolean |
| `videoMuted` | boolean |
| `videoLoop` | boolean |

### 响应式断点

| 断点 | 标签 | 画布宽 | 最小宽 | 最大宽 |
| --- | --- | --- | --- | --- |
| desktop | 桌面 | 1920 | 1024 |  |
| tablet | 平板 | 768 | 768 | 1023 |
| mobile | 手机 | 393 | 320 | 767 |

## 五、字段类型说明（51 种）

| 类型 | 档位 | 值形状 | 提示 |
| --- | --- | --- | --- |
| `number` | scalar | number（受 min/max/step 约束） |  |
| `text` | scalar | string |  |
| `select` | scalar | options[].value 之一；editable=true 时可自由输入 |  |
| `color` | scalar | 颜色字符串，建议 #RRGGBB（`rgb()` 会被产物层归一，但别依赖） |  |
| `toggle` | scalar | boolean |  |
| `slider` | scalar | number（min/max/step 必填于面板，写值仍按区间） |  |
| `textarea` | scalar | string（可多行） |  |
| `date` | scalar | 日期字符串（面板日期控件的产出格式） |  |
| `json` | json | 任意纯 JSON（禁函数 / 类实例 / NaN） | 该组件自己解释含义；写前读同类实例。 |
| `json-data` | json | 数据集形状通常由组件文档化属性优先；这里只放它接受的结构 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `group` | structured | 对象，子键见该字段的 fields[]（component_schema 会展开一层） | 按子键各自档位处理：标量子键可直写，复合子键仍需照抄同类实例。 |
| `file` | runtime | 媒体引用（id 或站点内路径） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `icon-picker` | identifier | 图标名字符串 | 合法图标名来自运行时资源，照抄同类实例最稳。 |
| `metric-icon-picker` | identifier | 指标图标名 | 同上：照抄同类实例。 |
| `mapLibrary` | runtime | 地图资源引用（mapType 见字段声明：cad/tile/blueprint/globe/heatmap） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `datasource` | runtime | 数据源标识 | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `datafield` | runtime | 数据字段名 | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `deviceSelect` | runtime | 单个设备标识 | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `deviceMultiSelect` | runtime | 设备标识数组（maxSelectable 可限数量） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `tagMultiSelect` | runtime | 标签名数组（选项由 dynamicOptions 从当前设备的 ProductTag 现取） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `dbTable` | runtime | 库表名 | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `dbColumn` | runtime | 列名（columnFilter 可限 time/numeric） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `dataSourceInfo` | runtime | 数据源信息对象（由面板写入） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `global-datasource` | runtime | 全局数据源引用（配合 datasource_* 动作） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `action` | action | 不是数据值：点击触发注册在 actionHandlers 的动作 | 别把它当可写属性。 |
| `button-action` | action | 同上（按钮类组件的动作配置） | 别当普通键写。 |
| `keyValueMapping` | structured | 键值对集合（面板双列编辑写入） | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `menu-items` | structured | 菜单项数组（nested=true 时允许 children 子级） | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `pane-editor` | structured | 面板项数组 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `tab-editor` | structured | 标签页数组 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `list-editor` | structured | 列表项数组 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `tree-editor` | structured | 树节点数组（含层级） | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `cascader-options` | structured | 级联选项树数组 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `map-editor` | structured | 地图图层/点位集合 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `table-editor` | structured | 表格行列集合（表头 + 行数组） | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `row-filters` | structured | 行过滤条件数组 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `form-fields` | structured | 表单字段描述数组 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `api-field-picker` | runtime | 接口返回字段名 | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `api-columns-picker` | runtime | 接口返回的列集合 | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `tree-api-columns-picker` | runtime | 树形接口列集合 | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `chart-api-mapper` | runtime | 接口→图表数据映射（形状由 mapShape 声明，缺省 name-value） | 取值集合来自运行时（设备列表 / 库表结构 / 数据源清单 / 媒体库），**不要凭空造值**：先 `component_get` 找一个同类实例照抄，或干脆不写这个键（宁缺勿假）。 |
| `calendar-day-editor` | structured | 日历日配置 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `calendar-color-editor` | structured | 日历配色配置 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `calendar-grid-editor` | structured | 日历网格配置 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `calendar-basic-editor` | structured | 日历基础配置 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `category-values` | structured | 平行数组：categories / values（可含 colors 逐项配色，与类目等长） | 仍是两个（或三个）平行数组，长度必须对齐。 |
| `series-values` | structured | 多系列集合（系列名 + 各自数据 + 可选逐系列配色） | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `matrix-values` | structured | 矩阵（行×列数值） | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `dataset-transform` | structured | 数据加工步骤集合 | 结构没有 JSON Schema（属性面板是专用编辑器，只有 diagnose 校验），**别猜结构**：`component_get` 读一个同类实例，按它的形状写。 |
| `typed-input` | structured | 复合控件：typeKey 存类型串（options 见 valueTypes[].value），key 存值串；hasValue:false 的类型其值键为空 | 写它等价于分别写 typeKey 与 key 两个标量键，别把整个控件当一个值写。 |
| `schedule` | structured | 四模式定时器：内部编译成 repeat（秒串，interval 模式）与 crontab（5 段串，其余模式），互斥且只会有一个非空 | 直接写 repeat 或 crontab 键即可（跟老写法兼容）：repeat>0 = 每 N 秒，crontab = min hour dom mon dow。别写 schedule 键本身。 |

## 六、组件接口（136 个）

> 每个组件给出：分类、说明、默认尺寸、能力、可配置属性表（含嵌套一层）、事件/动作、默认配置摘要（完整 defaultConfig 见 companion JSON）。

### 分类：ccat_basic（23）

#### 文本 `text`

- **分类**：基础组件
- **说明**：文本组件，支持丰富排版、数据绑定、渐变文字、动画效果
- **默认尺寸**：240 × 80
- **能力**：resizable/rotatable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| content | 文本内容 | textarea | 可直写 |  |  |
| autoFit | 自适应大小 | toggle | 可直写 |  |  |
| fontFamily | 字体 | select | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 字重 | select | 可直写 |  |  |
| fontStyle | 字体样式 | select | 可直写 |  |  |
| lineHeight | 行高 | number | 可直写 |  |  |
| letterSpacing | 字间距 | number | 可直写 |  |  |
| textAlign | 水平对齐 | select | 可直写 |  |  |
| verticalAlign | 垂直对齐 | select | 可直写 |  |  |
| color | 文字颜色 | color | 可直写 |  |  |
| gradientEnabled | 渐变文字 | toggle | 可直写 |  |  |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| textDecoration | 文字装饰 | select | 可直写 |  |  |
| textShadowEnabled | 文字阴影 | toggle | 可直写 |  |  |
| textShadowColor | 阴影颜色 | color | 可直写 |  |  |
| textShadowBlur | 阴影模糊 | number | 可直写 |  |  |
| textShadowOffsetX | 阴影X偏移 | number | 可直写 |  |  |
| textShadowOffsetY | 阴影Y偏移 | number | 可直写 |  |  |
| backgroundEnabled | 背景 | toggle | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| padding | 内边距 | number | 可直写 |  |  |
| cursor | 鼠标样式 | select | 可直写 |  |  |
| hoverEffect | 悬停效果 | select | 可直写 |  |  |
| animation | 入场动画 | select | 可直写 |  |  |
| animationDuration | 入场动画时长(ms) | number | 可直写 |  |  |
| loopAnimation | 循环动画 | select | 可直写 |  |  |
| loopAnimationDuration | 循环动画时长(ms) | number | 可直写 |  |  |
| overflow | 溢出处理 | select | 可直写 |  |  |
| marqueeDirection | 跑马灯方向 | select | 可直写 |  |  |
| marqueeSpeed | 跑马灯速度(ms) | number | 可直写 |  |  |

**事件**：`点击`、`双击`
**动作**：`更新内容`、`更新样式`、`高亮`

**默认配置（defaultConfig）**

```json
{"content":"文本内容","autoFit":true,"fontFamily":"inherit","fontSize":16,"fontWeight":"normal","fontStyle":"normal","color":"#1a1a2e","textAlign":"center","verticalAlign":"middle","lineHeight":1.5,"letterSpacing":0,"gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","textDecoration":"none","textShadowEnabled":false,"textShadowColor":"rgba(0,0,0,0.5)","textShadowBlur":4,"textShadowOffsetX":1,"textShadowOffsetY":1,"backgroundEnabled":false,"backgroundColor":"#1a1a2e","backgroundOpacity":80,"borderEnabled":false,"borderColor":"#1a1a2e","borderWidth":1,"borderRadius":4,"padding":8,"cursor":"default","hoverEffect":"none","animation":"none","animationDuration":500,"loopAnimation":"none","loopAnimationDuration":2000,"overflow":"hidden","marqueeDirection":"left","marqueeSpeed":5000}
```

#### 指标卡 `metric`

- **分类**：基础组件
- **说明**：数据驱动的指标显示组件，支持 API 轮询、认证联动、实时数值、趋势百分比和状态颜色
- **默认尺寸**：220 × 120
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataMode | 数据模式 | select | 可直写 |  | 静态值：手动填写；API 轮询：配置 HTTP 接口自动拉取；数据源绑定：关联编辑器数据源 |
| value | 默认值 | text | 可直写 |  | 静态值或无数据时显示的值 |
| apiUrl | API 地址 | text | 可直写 |  |  |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取，不轮询 |
| apiDataPath | 数据路径 | text | 可直写 |  | 从 JSON 响应中提取值的路径，如 data.value 或 result.score |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后自动从认证组件读取 Token 并注入 Authorization header |
| dataSourceId | 数据源 | datasource | 勿凭空造 |  |  |
| field | 数据字段 | datafield | 勿凭空造 |  |  |
| title | 标题 | text | 可直写 |  |  |
| subtitle | 副标题 | text | 可直写 |  |  |
| unit | 单位 | text | 可直写 |  |  |
| precision | 小数位数 | number | 可直写 | 1 |  |
| prefix | 前缀 | text | 可直写 |  |  |
| suffix | 后缀 | text | 可直写 |  |  |
| icon | 图标 | metric-icon-picker | 照抄实例 |  |  |
| layout | 布局 | select | 可直写 |  |  |
| showTrend | 显示趋势 | toggle | 可直写 |  | 数值变化时显示上下箭头和百分比 |
| color | 主题色 | color | 可直写 | "#2196F3" |  |
| valueColor | 数值颜色 | color | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| subtitleColor | 副标题颜色 | color | 可直写 |  |  |
| unitColor | 单位颜色 | color | 可直写 |  |  |
| prefixColor | 前缀颜色 | color | 可直写 | "" | 留空则跟随单位颜色 |
| suffixColor | 后缀颜色 | color | 可直写 | "" | 留空则跟随单位颜色 |
| fontSize | 数值字号 | number | 可直写 | 28 |  |
| titleFontSize | 标题字号 | number | 可直写 | 11 |  |
| subtitleFontSize | 副标题字号 | number | 可直写 | 10 |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 | 4 |  |
| padding | 内边距 | number | 可直写 | 12 |  |
| statusRules | 状态规则 | list-editor | 写前读实例 |  | 按数值区间匹配状态颜色与标签，命中顺序从上到下 |
| ↳ min | 最小值 | number | 可直写 |  |  |
| ↳ max | 最大值(不含) | number | 可直写 |  |  |
| ↳ color | 颜色 | color | 可直写 | "#4caf50" |  |
| ↳ label | 标签 | text | 可直写 |  |  |

**事件**：`点击`
**动作**：无

**默认配置（defaultConfig）**

```json
{"dataMode":"static","dataSourceId":"","field":"","value":"--","apiUrl":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","authEnabled":false,"title":"指标名称","subtitle":"","unit":"","precision":1,"prefix":"","suffix":"","showTrend":true,"icon":"","layout":"vertical","color":"#2196F3","titleColor":"rgba(255,255,255,0.5)","subtitleColor":"rgba(255,255,255,0.35)","valueColor":"#2196F3","unitColor":"rgba(255,255,255,0.4)","prefixColor":"","suffixColor":"","fontSize":28,"titleFontSize":11,"subtitleFontSize":10,"backgroundColor":"rgba(0,0,0,0.2)","borderRadius":4,"padding":12,"statusRules":[]}
```

#### 进度条 `progress`

- **分类**：基础组件
- **说明**：数据驱动的进度条组件，支持线性/圆形、渐变、条纹动画、状态色与 API/数据源绑定
- **默认尺寸**：260 × 48
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataMode | 数据模式 | select | 可直写 |  | 静态值：手动填写；API 轮询：配置 HTTP 接口自动拉取；数据源绑定：关联编辑器数据源 |
| value | 默认值 | number | 可直写 |  | 静态值或无数据时显示的值（数字取值失败保持现状，不闪 0） |
| apiUrl | API 地址 | text | 可直写 |  |  |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取，不轮询 |
| apiDataPath | 数据路径 | text | 可直写 |  | 从 JSON 响应中提取值的路径，如 data.value 或 result.score |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后自动从认证组件读取 Token 并注入 Authorization header |
| dataSourceId | 数据源 | datasource | 勿凭空造 |  |  |
| field | 数据字段 | datafield | 勿凭空造 |  |  |
| max | 最大值 | number | 可直写 | 100 | 进度百分比按 value/max 换算 |
| shape | 形状 | select | 可直写 |  |  |
| showLabel | 显示百分比 | toggle | 可直写 |  |  |
| labelPosition | 标签位置 | select | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| height | 条高(px) | number | 可直写 |  | 0 = 跟随尺寸档位 |
| circleSize | 圆径(px) | number | 可直写 |  |  |
| labelColor | 百分比颜色 | color | 可直写 | "" | 留空则跟随默认白色系 |
| status | 状态色 | select | 可直写 |  |  |
| color | 主题色 | color | 可直写 | "#2196F3" |  |
| trackColor | 轨道颜色 | color | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  |  |
| gradientTo | 渐变终点色 | color | 可直写 |  |  |
| striped | 条纹 | toggle | 可直写 |  |  |
| animated | 动画 | toggle | 可直写 |  | 条纹流动 / 预览模式进度增长 |
| strokeLinecap | 端点样式 | select | 可直写 |  |  |
| strokeWidth | 描边宽(px) | number | 可直写 |  |  |

**事件**：`点击`
**动作**：无

**默认配置（defaultConfig）**

```json
{"dataMode":"static","dataSourceId":"","field":"","value":60,"max":100,"apiUrl":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","authEnabled":false,"shape":"line","size":"medium","color":"#2196F3","trackColor":"rgba(255,255,255,0.08)","labelColor":"","gradientEnabled":false,"gradientTo":"#64B5F6","showLabel":true,"labelPosition":"right","striped":false,"animated":false,"status":"normal","strokeLinecap":"round","strokeWidth":6,"height":0,"circleSize":80}
```

#### 骨架屏 `skeleton`

- **分类**：基础组件
- **说明**：内容加载占位，支持预设模板与自定义行布局，可由接口探测驱动显隐
- **默认尺寸**：320 × 200
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| visibilityMode | 显隐模式 | select | 可直写 |  | 接口驱动：轮询下方接口，按结果自动显示/隐藏本组件 |
| bindUrl | 探测接口地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| bindMethod | 请求方式 | select | 可直写 |  |  |
| bindHeaders | 请求头(JSON) | text | 可直写 |  |  |
| bindBody | 请求体(JSON) | text | 可直写 |  |  |
| bindInterval | 轮询间隔(秒) | number | 可直写 |  | 0 = 仅探测一次，大于 0 则周期性刷新显隐状态 |
| bindAuthEnabled | 认证注入 | select | 可直写 | null | 与内容数据源同一口径：跟随站点全局 / 强制注入 / 公开接口明确不带 |
| hideOnError | 请求失败隐藏 | toggle | 可直写 | false | 开：探测失败时隐藏本组件；关：失败时继续显示 |
| preset | 预设模板 | text | 可直写 |  | 如 card；custom 为手动配置 |
| layout | 布局 | select | 可直写 |  |  |
| rows | 行配置 | list-editor | 写前读实例 |  |  |
| ↳ label | 标签 | text | 可直写 |  |  |
| baseColor | 底色 | color | 可直写 |  |  |
| highlightColor | 高亮色 | color | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 | 1500 |  |
| gap | 间距(px) | number | 可直写 | 10 |  |
| paddingX | 内边距X | number | 可直写 | 16 |  |
| paddingY | 内边距Y | number | 可直写 | 16 |  |
| borderRadius | 圆角(px) | number | 可直写 | 4 |  |
| bgColor | 背景色 | color | 可直写 | "transparent" |  |
| avatarSize | 头像尺寸 | number | 可直写 | 40 | 布局含头像时生效 |
| avatarGap | 头像间距 | number | 可直写 | 12 |  |

**事件**：`点击`
**动作**：无

**默认配置（defaultConfig）**

```json
{"visibilityMode":"always","bindUrl":"","bindMethod":"GET","bindHeaders":"","bindBody":"","bindInterval":0,"bindAuthEnabled":null,"hideOnError":false,"preset":"custom","layout":"simple","rows":[],"baseColor":"rgba(255,255,255,0.08)","highlightColor":"rgba(255,255,255,0.15)","animation":"wave","animationDuration":1500,"gap":10,"paddingX":16,"paddingY":16,"borderRadius":4,"bgColor":"transparent","avatarSize":40,"avatarGap":12}
```

#### 加载动画 `spin`

- **分类**：基础组件
- **说明**：加载中动画，支持圆环/点阵/条形变体，可由接口探测驱动显隐
- **默认尺寸**：80 × 80
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| visibilityMode | 显隐模式 | select | 可直写 |  | 接口驱动：轮询下方接口，按结果自动显示/隐藏本组件 |
| bindUrl | 探测接口地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| bindMethod | 请求方式 | select | 可直写 |  |  |
| bindHeaders | 请求头(JSON) | text | 可直写 |  |  |
| bindBody | 请求体(JSON) | text | 可直写 |  |  |
| bindInterval | 轮询间隔(秒) | number | 可直写 |  | 0 = 仅探测一次，大于 0 则周期性刷新显隐状态 |
| bindAuthEnabled | 认证注入 | select | 可直写 | null | 与内容数据源同一口径：跟随站点全局 / 强制注入 / 公开接口明确不带 |
| hideOnError | 请求失败隐藏 | toggle | 可直写 | false | 开：探测失败时隐藏本组件；关：失败时继续显示 |
| variant | 变体 | select | 可直写 |  |  |
| tip | 提示文字 | text | 可直写 |  |  |
| tipPosition | 文字位置 | select | 可直写 |  |  |
| tipFontSize | 文字字号 | number | 可直写 | 13 |  |
| tipColor | 文字颜色 | color | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| customSize | 自定义尺寸(px) | number | 可直写 |  | 0 = 跟随尺寸档位 |
| color | 颜色 | color | 可直写 | "#2196F3" |  |
| speed | 速度(秒/圈) | number | 可直写 | 1 |  |
| strokeWidth | 描边宽(px) | number | 可直写 | 3 |  |
| gradientEnabled | 渐变 | toggle | 可直写 |  |  |
| gradientFrom | 渐变起点色 | color | 可直写 |  |  |
| gradientTo | 渐变终点色 | color | 可直写 |  |  |

**事件**：`点击`
**动作**：无

**默认配置（defaultConfig）**

```json
{"visibilityMode":"always","bindUrl":"","bindMethod":"GET","bindHeaders":"","bindBody":"","bindInterval":0,"bindAuthEnabled":null,"hideOnError":false,"variant":"circle","size":"medium","customSize":0,"color":"#2196F3","speed":1,"strokeWidth":3,"gradientEnabled":false,"gradientFrom":"#3B6FD4","gradientTo":"#8B5CF6","tip":"","tipPosition":"bottom","tipFontSize":13,"tipColor":"rgba(255,255,255,0.5)"}
```

#### 空态占位 `empty-state`

- **分类**：基础组件
- **说明**：无数据占位组件，支持预设图标、渐变光晕、操作按钮与判空驱动的显隐
- **默认尺寸**：320 × 240
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| visibilityMode | 显隐模式 | select | 可直写 |  | 接口驱动：轮询下方接口，按结果自动显示/隐藏本组件 |
| bindUrl | 探测接口地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| bindMethod | 请求方式 | select | 可直写 |  |  |
| bindHeaders | 请求头(JSON) | text | 可直写 |  |  |
| bindBody | 请求体(JSON) | text | 可直写 |  |  |
| bindInterval | 轮询间隔(秒) | number | 可直写 |  | 0 = 仅探测一次，大于 0 则周期性刷新显隐状态 |
| bindAuthEnabled | 认证注入 | select | 可直写 | null | 与内容数据源同一口径：跟随站点全局 / 强制注入 / 公开接口明确不带 |
| bindDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值用于判空，支持点路径；留空用整个响应 |
| emptyWhen | 判空规则 | select | 可直写 |  |  |
| showWhenEmpty | 空值显示 | toggle | 可直写 | true | 开：返回值算空则显示占位；关：算空则隐藏 |
| hideOnError | 请求失败隐藏 | toggle | 可直写 | true | 开：探测失败时隐藏占位；关：失败时继续显示 |
| icon | 图标 | text | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| description | 描述 | text | 可直写 |  |  |
| showButton | 显示按钮 | toggle | 可直写 |  |  |
| buttonAction | 按钮行为 | select | 可直写 |  |  |
| buttonText | 按钮文字 | text | 可直写 |  |  |
| buttonHref | 按钮链接 | text | 可直写 |  |  |
| buttonTarget | 链接打开方式 | select | 可直写 |  |  |
| iconSize | 图标尺寸 | number | 可直写 | 64 |  |
| iconColor | 图标颜色 | color | 可直写 |  |  |
| iconGradientEnabled | 光晕渐变 | toggle | 可直写 |  |  |
| iconGradientFrom | 光晕起点色 | color | 可直写 |  |  |
| iconGradientTo | 光晕终点色 | color | 可直写 |  |  |
| iconEntrance | 入场动画 | select | 可直写 |  |  |
| iconAnimation | 循环动画 | select | 可直写 |  |  |
| iconAnimDuration | 动画时长(ms) | number | 可直写 | 640 |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 | 16 |  |
| descColor | 描述颜色 | color | 可直写 |  |  |
| descFontSize | 描述字号 | number | 可直写 | 13 |  |
| descMaxWidth | 描述宽度(%) | number | 可直写 | 84 |  |
| buttonColor | 按钮文字色 | color | 可直写 |  |  |
| buttonBgColor | 按钮背景色 | color | 可直写 |  |  |
| buttonFontSize | 按钮字号 | number | 可直写 | 13 |  |
| bgColor | 背景色 | color | 可直写 | "transparent" |  |
| padding | 内边距(px) | number | 可直写 | 24 |  |
| gap | 间距(px) | number | 可直写 | 12 |  |

**事件**：`点击`
**动作**：无

**默认配置（defaultConfig）**

```json
{"visibilityMode":"always","bindUrl":"","bindMethod":"GET","bindHeaders":"","bindBody":"","bindInterval":0,"bindAuthEnabled":null,"bindDataPath":"","emptyWhen":"emptyValue","showWhenEmpty":true,"hideOnError":false,"preset":"custom","icon":"material:inbox","title":"暂无数据","description":"","showButton":false,"buttonAction":"link","buttonText":"刷新","buttonHref":"","buttonTarget":"_self","iconSize":64,"iconColor":"rgba(255,255,255,0.28)","iconGradientEnabled":false,"iconGradientFrom":"rgba(79,195,247,0.45)","iconGradientTo":"rgba(79,195,247,0.08)","iconEntrance":"none","iconAnimation":"none","iconAnimDuration":640,"titleColor":"rgba(255,255,255,0.62)","titleFontSize":16,"descColor":"rgba(255,255,255,0.42)","descFontSize":13,"descMaxWidth":84,"bgColor":"transparent","padding":24,"gap":12,"buttonColor":"#FF9800","buttonBgColor":"rgba(255,152,0,0.16)","buttonFontSize":13}
```

#### 头像 `avatar`

- **分类**：基础组件
- **说明**：身份头像组件：支持远程图片链接或 API 动态数据（可接入认证体系），图片/名称首字母/占位图标三级降级，登录态徽章
- **默认尺寸**：80 × 80
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| name | 名称 | text | 可直写 |  | 兜底名称：无图片或 API 未返回时显示首字符 |
| alt | 替代文字 | text | 可直写 |  | 无障碍描述，图片无法显示时展示 |
| sourceMode | 数据来源 | select | 可直写 |  | 直接图片：填写远程链接；API 数据：动态请求并勾选返回字段 |
| src | 远程图片链接 | text | 可直写 |  | 直接模式：填写远程图片地址（完整链接或相对路径） |
| apiUrl | API 地址 | text | 可直写 |  | API 模式：完整地址直连；相对路径自动拼接全局 baseUrl |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后请求自动携带认证 Token，登录后获取用户数据 |
| apiDataPath | 数据路径 | text | 可直写 |  | 响应对象取值路径，留空取整个响应 |
| apiFieldPicker | 字段识别 | api-field-picker | 勿凭空造 |  | 获取字段后自动识别图片与名称字段，勾选确认；也可手动填写 |
| sizeMode | 尺寸模式 | select | 可直写 |  | 铺满组件：头像随画布拖拽缩放；固定：使用下方固定像素 |
| size | 大小 | number | 可直写 |  |  |
| shape | 形状 | select | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| fontSize | 文字字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| objectFit | 图片填充 | select | 可直写 |  |  |
| badgeMode | 徽章模式 | select | 可直写 |  |  |
| badgeColor | 徽章颜色 | color | 可直写 |  |  |
| badgeSize | 徽章大小 | number | 可直写 |  |  |
| badgePosition | 徽章位置 | select | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"name":"A","alt":"","text":"","sourceMode":"direct","src":"","authEnabled":false,"apiUrl":"","apiMethod":"GET","apiDataPath":"","avatarField":"avatar","nameField":"name","bindMode":"none","syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage","sizeMode":"fill","size":48,"shape":"circle","bgColor":"rgba(255,152,0,0.15)","textColor":"#FF9800","fontSize":18,"fontWeight":"600","borderEnabled":false,"borderColor":"rgba(255,255,255,0.2)","borderWidth":2,"objectFit":"cover","badgeMode":"none","showBadge":false,"badgeColor":"#4CAF50","badgeSize":12,"badgePosition":"bottom-right"}
```

#### 返回顶部 `backtop`

- **分类**：基础组件
- **说明**：滚动返回顶部按钮，支持图标/滚动进度环/渐变光晕、固定或绝对定位、悬停动效、可绑定滚动容器
- **默认尺寸**：44 × 44
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| shape | 形状 | select | 可直写 |  |  |
| size | 按钮大小 | number | 可直写 |  |  |
| icon | 图标 | icon-picker | 照抄实例 |  | 留空使用默认向上箭头 |
| iconSize | 图标大小 | number | 可直写 |  |  |
| showText | 显示文字 | toggle | 可直写 |  |  |
| text | 文字内容 | text | 可直写 |  |  |
| textSize | 文字字号 | number | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| bgColorHover | 悬停背景色 | color | 可直写 |  |  |
| gradientEnabled | 渐变背景 | toggle | 可直写 |  | 用品牌青蓝渐变替代纯色背景，视觉更立体 |
| gradientFrom | 渐变起色 | color | 可直写 |  |  |
| gradientTo | 渐变止色 | color | 可直写 |  |  |
| iconColor | 图标颜色 | color | 可直写 |  |  |
| iconColorHover | 悬停图标色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderRadius | 圆角(圆角形状) | number | 可直写 |  |  |
| boxShadow | 阴影 | toggle | 可直写 |  |  |
| hoverScale | 悬停放大 | toggle | 可直写 |  | 开启后鼠标悬停时轻轻放大，增强点击反馈 |
| progressRing | 滚动进度环 | toggle | 可直写 |  | 在按钮外围绘制环形进度条，直观展示当前滚动进度 |
| ringColor | 进度环颜色 | color | 可直写 |  |  |
| ringWidth | 进度环宽度 | number | 可直写 |  |  |
| ringTrackColor | 进度环底色 | color | 可直写 |  |  |
| scrollTarget | 滚动容器(可选) | text | 可直写 |  | 回顶与进度环作用的滚动容器不是 window 时，填它的 CSS 选择器，如 #list |

**默认配置（defaultConfig）**

```json
{"shape":"circle","size":44,"icon":"","iconSize":24,"showText":false,"text":"顶部","textSize":11,"bgColor":"rgba(255,152,0,0.15)","bgColorHover":"rgba(255,152,0,0.25)","gradientEnabled":false,"gradientFrom":"rgba(59,111,212,0.85)","gradientTo":"rgba(14,165,233,0.9)","iconColor":"#FF9800","iconColorHover":"#ffffff","textColor":"#FF9800","borderEnabled":false,"borderColor":"rgba(255,152,0,0.3)","borderWidth":1,"borderRadius":50,"boxShadow":true,"hoverScale":true,"progressRing":false,"ringColor":"#FF9800","ringWidth":3,"ringTrackColor":"rgba(255,255,255,0.15)","scrollTarget":""}
```

#### 标签 `tag`

- **分类**：基础组件
- **说明**：标签组件：支持颜色预设/风格/尺寸/可关闭/图标，可绑定接口按返回值映射为状态色（红灯绿灯式）
- **默认尺寸**：80 × 26
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 文字 | text | 可直写 |  |  |
| icon | 图标 | icon-picker | 照抄实例 |  |  |
| iconSize | 图标大小 | number | 可直写 |  |  |
| closable | 可关闭 | toggle | 可直写 |  |  |
| apiUrl | 状态接口地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 取值路径 | text | 可直写 |  | 从响应取此路径的值进行映射与判断，留空取整个响应 |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 = 仅拉取一次；旧键 bindInterval 自动兼容 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| dataMode | 数据模式 | select | 可直写 | "static" | 静态：固定文字与颜色；绑定接口：按接口返回值映射状态色（如 pending→警告、success→成功）。接口地址在右侧「API」标签页配置 |
| judgeMode | 判色方式 | select | 可直写 | "exact" | 精确值：返回某值时套用预设色；数值区间：按≥阈值从高到低匹配，适合红灯绿灯式指标（如温度、占比、电量） |
| valuePolicies | 值→状态映射 | list-editor | 写前读实例 |  | 接口返回该值时套用对应颜色预设；未命中则用「样式」组的「颜色预设」 |
| ↳ value | 返回值 | text | 可直写 | "" |  |
| ↳ preset | 状态色 | select | 可直写 | "success" |  |
| thresholds | 阈值→状态色 | list-editor | 写前读实例 |  | 从上到下依次判断「返回值 ≥ 阈值」：命中即套用预设；全部未命中则用「颜色预设」。例如 90→成功、60→警告、0→错误 |
| ↳ threshold | 阈值(≥) | number | 可直写 | 0 |  |
| ↳ preset | 状态色 | select | 可直写 | "success" |  |
| useValueAsText | 用返回值当文字 | toggle | 可直写 |  | 开启后把接口返回值直接作为标签文字显示 |
| emptyWhen | 判空规则 | select | 可直写 |  |  |
| showWhenEmpty | 空值显示 | toggle | 可直写 |  | 开：返回值算空则显示(保持静态外观)；关：算空则隐藏 |
| hideOnError | 请求失败隐藏 | toggle | 可直写 |  |  |
| showLoading | 加载态 | toggle | 可直写 | true | 首次请求期间显示灰色加载态，避免空白/闪烁 |
| bindTimeout | 请求超时(秒) | number | 可直写 |  | 0=不设超时；超过时限按请求失败处理 |
| errorPreset | 失败状态色 | select | 可直写 | "error" | 请求失败且未开启「请求失败隐藏」时套用的状态色 |
| colorPreset | 颜色预设 | select | 可直写 |  |  |
| variant | 风格 | select | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| customBg | 自定义背景 | color | 可直写 |  |  |
| customColor | 自定义文字色 | color | 可直写 |  |  |
| customBorder | 自定义描边色 | color | 可直写 |  | 仅描边风格生效；留空用预设描边色 |
| borderRadius | 圆角 | number | 可直写 |  |  |
| fontSize | 字号(0=自动) | number | 可直写 |  |  |
| fontWeight | 字重 | select | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"text":"标签","colorPreset":"primary","variant":"light","size":"medium","closable":false,"icon":"","iconSize":14,"customBg":"","customColor":"","customBorder":"","borderRadius":4,"fontSize":0,"fontWeight":"normal","dataMode":"static","apiUrl":"","apiMethod":"GET","apiDataPath":"","apiInterval":0,"authEnabled":false,"judgeMode":"exact","valuePolicies":[],"thresholds":[],"useValueAsText":false,"emptyWhen":"emptyValue","showWhenEmpty":true,"hideOnError":false,"showLoading":true,"bindTimeout":0,"errorPreset":"error"}
```

#### 开关 `switch`

- **分类**：基础组件
- **说明**：控制型开关：接口轮询回读真实开/关状态，可点击翻转并派发「值变更」事件（事件面板绑「调用接口」下发命令）；填字段名可参与表单提交
- **默认尺寸**：200 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataMode | 数据模式 | select | 可直写 | "static" | 静态：固定状态；绑定接口：轮询接口回读真实开/关（接口地址在右侧「API」标签页配置）。开启交互时，点击乐观翻转、下一次轮询自动校正 |
| interactive | 可点击 | toggle | 可直写 | true | 开：点击翻转状态并派发「值变更」事件（事件面板可绑「调用接口」下发开/关命令）；关：只读纯展示 |
| onValue | 「开」期望值 | text | 可直写 |  | 接口返回该值（不区分大小写）视为开；留空用内置词表（on/open/运行/在线…） |
| offValue | 「关」期望值 | text | 可直写 |  | 接口返回该值视为关；留空用内置词表（off/停止/离线…） |
| apiUrl | 状态接口地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取，不轮询 |
| apiDataPath | 取值路径 | text | 可直写 |  | 从响应取此路径的值判定开/关，留空取整个响应 |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后自动从认证组件读取 Token 并注入 Authorization header |
| label | 标签文字 | text | 可直写 |  |  |
| checked | 默认状态为开 | toggle | 可直写 |  |  |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| fieldName | 字段名 | text | 可直写 |  | 填写后该开关参与表单容器提交（提交布尔值 true/false）；留空则为纯控制开关 |
| required | 必填 | toggle | 可直写 |  | 开启后必须打开开关才能提交（提交时统一拦截并提示） |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| helperText | 帮助文字 | text | 可直写 |  | 开关下方常驻说明文字，校验出错时让位于错误提示 |
| disabled | 禁用 | toggle | 可直写 |  | 灰显且不可点击；表单提交时跳过该字段 |
| textColor | 文字颜色 | color | 可直写 |  |  |
| accentColor | 开启颜色 | color | 可直写 |  | 开启时滑块与轨道的颜色 |
| fontSize | 字号 | number | 可直写 |  |  |
| trackOffColor | 关闭轨道色 | color | 可直写 |  |  |
| trackOffOpacity | 关闭轨道透明度 | slider | 可直写 |  |  |
| trackOnOpacity | 开启轨道透明度 | slider | 可直写 |  |  |
| thumbOffColor | 关闭滑块色 | color | 可直写 |  |  |
| bgColor | 底色 | color | 可直写 |  | 留空为透明；底色挂在缩放内层，会随拖动框一起放大缩小 |
| borderColor | 边框色 | color | 可直写 |  | 留空无边框；配合下方圆角使用 |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 | 0 | 面板值 × 10 = 实际像素（与表单组其它控件同一口径）；需设置底色或边框后才可见 |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| opacity | 不透明度 | slider | 可直写 | 1 |  |
| fontWeight | 标签字重 | select | 可直写 | 400 |  |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 水平对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |

**事件**：`点击`、`值变更`
**动作**：无

**默认配置（defaultConfig）**

```json
{"label":"设备电源","checked":false,"labelPlacement":"right","size":"medium","interactive":true,"onValue":"","offValue":"","fieldName":"","required":false,"validateMessage":"","errorColor":"#f44336","helperText":"","disabled":false,"textColor":"#333333","accentColor":"#1976d2","fontSize":14,"scaleFit":true,"align":"center","vAlign":"center","dataMode":"static","apiUrl":"","apiPath":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","apiHeaders":"","apiBody":"","authEnabled":false}
```

#### 徽标 `badge`

- **分类**：基础组件
- **说明**：数字/文字/圆点徽标，支持四角定位、独立显示、边框
- **默认尺寸**：80 × 30
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| variant | 类型 | select | 可直写 |  |  |
| content | 内容 | text | 可直写 |  |  |
| max | 最大值 | number | 可直写 |  |  |
| position | 位置 | select | 可直写 |  |  |
| triggerText | 触发文字 | text | 可直写 |  |  |
| color | 徽标色 | color | 可直写 |  |  |
| gradientEnabled | 渐变 | toggle | 可直写 |  |  |
| gradientFrom | 渐变起色 | color | 可直写 |  |  |
| gradientTo | 渐变止色 | color | 可直写 |  |  |
| textColor | 文字色 | color | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| dotSize | 圆点大小 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| minWidth | 最小宽度 | number | 可直写 |  |  |
| height | 高度 | number | 可直写 |  |  |
| padding | 内边距 | number | 可直写 |  |  |
| showBorder | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| offsetX | 水平偏移 | number | 可直写 |  |  |
| offsetY | 垂直偏移 | number | 可直写 |  |  |
| triggerColor | 触发文字色 | color | 可直写 |  |  |
| triggerFontSize | 触发文字字号 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"content":"5","variant":"number","position":"top-right","color":"#F44336","gradientEnabled":false,"gradientFrom":"#3B6FD4","gradientTo":"#8B5CF6","textColor":"#ffffff","fontSize":11,"dotSize":8,"borderRadius":10,"minWidth":16,"height":16,"padding":2,"showBorder":false,"borderColor":"#ffffff","borderWidth":2,"max":99,"offsetX":0,"offsetY":0,"triggerText":"消息","triggerColor":"rgba(255,255,255,0.7)","triggerFontSize":14}
```

#### 链接按钮 `link-button`

- **分类**：基础组件
- **说明**：导航型按钮（是链接不是表单控件）：四种风格变体 + 渐变底 + 新窗口打开 + 悬浮上浮/辉光；整块可点，href 原样保留
- **默认尺寸**：168 × 48
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 按钮文字 | text | 可直写 |  |  |
| link | 跳转链接 | text | 可直写 |  | 站内页填站点内路径（如 /projects）；外链填完整地址；留空 = 不可点（纯外观） |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| variant | 风格 | select | 可直写 |  |  |
| customBg | 自定义底色 | color | 可直写 |  | 留空用风格预设底 |
| customColor | 文字色 | color | 可直写 |  | 留空用风格预设文字色 |
| gradientEnabled | 渐变底 | toggle | 可直写 |  |  |
| gradientFrom | 渐变起色 | color | 可直写 |  |  |
| gradientTo | 渐变止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| radius | 圆角 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 字重 | select | 可直写 |  |  |
| borderColor | 描边颜色 | color | 可直写 |  | 描边风格默认用色；其余风格可不填 |
| borderWidth | 描边粗细 | number | 可直写 |  |  |
| textAlign | 画布内位置 | select | 可直写 |  |  |
| hoverEffect | 悬停效果 | select | 可直写 |  | 内容站惯例：悬停上浮/辉光；发布产物带 CSS transition，编辑画布内不响应 |

**默认配置（defaultConfig）**

```json
{"text":"开始了解","link":"","linkTarget":"_self","variant":"primary","customBg":"","customColor":"","gradientEnabled":false,"gradientFrom":"#fbbf24","gradientTo":"#ef9f27","gradientDirection":"135deg","radius":12,"paddingX":28,"paddingY":14,"fontSize":16,"fontWeight":"600","borderColor":"rgba(255,255,255,0.28)","borderWidth":1,"hoverEffect":"liftGlow","textAlign":"center"}
```

#### 主视觉段 `hero-band`

- **分类**：基础组件
- **说明**：内容站首屏主视觉：徽章胶囊 + 渐变字标题 + 副标题 + 描述 + CTA 按钮组（每钮带链接/打开方式，无链不可点），通栏色带可透出页面背景
- **默认尺寸**：1440 × 560
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| badgeText | 徽章文字 | text | 可直写 |  | 标题上方的小胶囊（emoji 直接打进文字即可）；留空 = 不渲染 |
| title | 主标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 主标题字号 | number | 可直写 |  |  |
| subtitle | 副标题 | text | 可直写 |  | 留空 = 不渲染 |
| subtitleFontSize | 副标题字号 | number | 可直写 |  |  |
| description | 描述 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| descriptionFontSize | 描述字号 | number | 可直写 |  |  |
| gradientEnabled | 标题渐变字 | toggle | 可直写 |  |  |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| ctaItems | CTA 按钮组 | list-editor | 写前读实例 |  | 每钮 = 一枚内嵌 link-button（外观共用裁决，链接契约逐字同名）；渐变底暂未开放，需要时改用独立 link-button 件 |
| ↳ text | 按钮文字 | text | 可直写 | "按钮" |  |
| ↳ link | 跳转链接 | text | 可直写 | "" | 站内页填路径（如 /projects）；外链填完整地址；留空 = 该钮不可点（诚实外观） |
| ↳ linkTarget | 打开方式 | select | 可直写 | "_self" |  |
| ↳ variant | 风格 | select | 可直写 | "primary" |  |
| ctaGap | 按钮间距 | number | 可直写 |  |  |
| ctaHoverEffect | 按钮悬停 | select | 可直写 |  | 发布产物带 CSS 类规则（同 link-button 口径）；编辑画布内不响应 |
| titleColor | 主标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading)；开启渐变字时本项不参与 |
| subtitleColor | 副标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| descriptionColor | 描述色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-muted) |
| bgKind | 背景 | select | 可直写 |  | 参考站 hero 常直接坐在页面级深色渐变底上（主题背景层负责），band 本身默认无底 |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface) |
| align | 内容对齐 | select | 可直写 |  |  |
| contentMaxWidth | 内容限宽 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| radius | 色带圆角 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"badgeText":"","title":"把创意做成产品","titleFontSize":48,"subtitleFontSize":20,"subtitle":"一句话讲清这个产品是什么","description":"两到三行描述：给谁用、解决什么、凭什么不一样。","descriptionFontSize":15,"gradientEnabled":false,"gradientFrom":"#fbbf24","gradientTo":"#ef9f27","gradientDirection":"to-right","titleColor":"","subtitleColor":"","descriptionColor":"","ctaItems":[{"text":"开始了解","link":"","linkTarget":"_self","variant":"primary"},{"text":"查看项目","link":"","linkTarget":"_self","variant":"outline"}],"ctaGap":16,"ctaHoverEffect":"liftGlow","bgKind":"none","bgColor":"","align":"center","contentMaxWidth":1120,"paddingY":96,"paddingX":48,"radius":0}
```

#### 通栏版式段 `section-band`

- **分类**：基础组件
- **说明**：内容站通栏区块骨架：色带背景 + 内容居中限宽 + 标题/引导语槽（标题可渐变字、色带可留空随主题令牌）
- **默认尺寸**：1440 × 420
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| gradientEnabled | 标题渐变字 | toggle | 可直写 |  |  |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading)；开启渐变字时本项不参与 |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| bgKind | 背景 | select | 可直写 |  | 渐变底本次不立词：等反推真机撞到局部渐变色带再裁词表（裁决） |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透明面板感可填 rgba(…,0.5) |
| dividerEnabled | 底部分隔线 | toggle | 可直写 |  |  |
| dividerColor | 分隔线色 | color | 可直写 |  | 留空随主题令牌 var(--wc-border) |
| align | 内容对齐 | select | 可直写 |  |  |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | band 通栏、内容居中限宽（参考站 860~1000px 惯例） |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| radius | 色带圆角 | number | 可直写 |  | 0 = 直角通栏；>0 = 半透明面板感 |

**默认配置（defaultConfig）**

```json
{"title":"版块标题","lead":"一段引导语，说明这个版块讲什么。","titleFontSize":30,"leadFontSize":15,"gradientEnabled":false,"gradientFrom":"#fbbf24","gradientTo":"#ef9f27","gradientDirection":"to-right","titleColor":"","leadColor":"","bgKind":"color","bgColor":"","dividerEnabled":false,"dividerColor":"","align":"center","contentMaxWidth":1000,"paddingY":72,"paddingX":48,"radius":0}
```

#### 内容卡网格 `feature-cards`

- **分类**：基础组件
- **说明**：内容站特性/价值/定价卡网格：标题引导语槽 + 数据驱动卡片阵列（每卡 emoji 图标/标题/描述，整卡可点带链接/打开方式，无链不可点），auto-fit 响应网格或定列
- **默认尺寸**：1440 × 520
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading) |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| items | 卡片条目 | list-editor | 写前读实例 |  | 每卡 = icon+标题+描述，整卡可点（链接契约与 image/hero-band 逐字同名）；逐卡徽标/CTA 暂未开放（撞了再立词） |
| ↳ icon | 图标（emoji） | text | 可直写 | "" | emoji 或单字符直接填入（如 🚀）；留空 = 不出图标槽 |
| ↳ title | 卡片标题 | text | 可直写 | "特性" | 留空 = 该条整张卡不渲染（幽灵卡 = 假占位，诚实丢弃） |
| ↳ desc | 描述 | textarea | 可直写 | "" | 留空 = 不渲染描述槽；换行按原样呈现 |
| ↳ link | 跳转链接 | text | 可直写 | "" | 站内页填路径（如 /projects）；外链填完整地址；留空 = 整卡不可点（诚实外观） |
| ↳ linkTarget | 打开方式 | select | 可直写 | "_self" |  |
| columnMode | 列模式 | select | 可直写 |  | 自动适配 = 参考站 auto-fit minmax 响应网格（按卡最小宽折行）；固定列数 = 定价三列类惯例 |
| columns | 列数 | number | 可直写 |  |  |
| cardMinWidth | 卡最小宽 | number | 可直写 |  | 参考站 minmax(260px,1fr) 惯例；容器越宽列自动越多 |
| gap | 卡片间距 | number | 可直写 |  |  |
| align | 标题对齐 | select | 可直写 |  | 标题/引导语位置（卡片内容随其继承） |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band 同尺：通栏摆放、内容居中限宽 |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| cardBg | 卡片底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透面板感可填 rgba(…,0.5) |
| cardRadius | 卡片圆角 | number | 可直写 |  |  |
| cardPadding | 卡片内边距 | number | 可直写 |  |  |
| cardBorderColor | 卡片描边色 | color | 可直写 |  | 留空随主题令牌 var(--wc-border) |
| cardBorderWidth | 卡片描边宽 | number | 可直写 |  | 0 = 不画描边 |
| cardHoverEffect | 卡片悬停 | select | 可直写 |  | 发布产物带 CSS 类规则（同 link-button 词表与出码口径）；编辑画布内不响应 |

**默认配置（defaultConfig）**

```json
{"title":"我们能做什么","titleFontSize":30,"lead":"一句话说明这组卡片讲什么。","leadFontSize":15,"titleColor":"","leadColor":"","align":"center","contentMaxWidth":1000,"paddingY":24,"paddingX":24,"columnMode":"auto","columns":3,"cardMinWidth":260,"gap":20,"cardBg":"","cardRadius":16,"cardPadding":20,"cardBorderColor":"","cardBorderWidth":1,"cardHoverEffect":"liftGlow","items":[{"icon":"⚡","title":"快速起步","desc":"模板与素材库让想法在几分钟内变成页面。","link":"","linkTarget":"_self"},{"icon":"🧩","title":"模块化区块","desc":"区块即积木：每块可独立编辑、复用与发布。","link":"","linkTarget":"_self"},{"icon":"🚀","title":"一键发布","desc":"生成静态产物，可部署到任意托管环境。","link":"","linkTarget":"_self"}]}
```

#### 站点页脚 `site-footer`

- **分类**：基础组件
- **说明**：内容站页脚：品牌名 + 分栏链接（列标题 group 聚合，每条链接带跳转/打开方式，无链诚实不可点）+ 版权行，通栏色带随主题令牌
- **默认尺寸**：1440 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| brand | 品牌名 | text | 可直写 |  | 留空 = 不渲染品牌行；logo 图像槽暂未开放（撞了再立词，画布可单摆 image 件） |
| links | 链接条目 | list-editor | 写前读实例 |  | 扁平列表按「列标题」自动分栏（与 image/hero-band/feature-cards 链接契约逐字同名） |
| ↳ group | 列标题 | text | 可直写 | "" | 同名列自动聚成一列（按首次出现排序）；留空 = 归入无题列 |
| ↳ text | 链接文字 | text | 可直写 | "链接" | 留空 = 该条整行不渲染（幽灵链接 = 假可点，诚实丢弃） |
| ↳ link | 跳转链接 | text | 可直写 | "" | 站内页填路径（如 /about）；外链填完整地址；留空 = 该条不可点（诚实外观） |
| ↳ linkTarget | 打开方式 | select | 可直写 | "_self" |  |
| copyright | 版权行 | text | 可直写 |  | 留空 = 不渲染版权行 |
| bgKind | 背景 | select | 可直写 |  | 渐变底不立词（同判据：页面级渐变归主题背景层） |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透明面板感可填 rgba(…,0.5) |
| topBorderColor | 顶分隔线色 | color | 可直写 |  | 留空随主题令牌 var(--wc-border) |
| topBorderWidth | 顶分隔线宽 | number | 可直写 |  | 0 = 不画顶分隔线 |
| align | 内容对齐 | select | 可直写 |  | 品牌行/版权行的水平位置；链接列内文字恒左排（页脚惯例） |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band 同尺：通栏摆放、内容居中限宽 |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"brand":"站点品牌","copyright":"© 2026 站点品牌. 保留所有权利。","links":[{"group":"产品","text":"功能概览","link":"/features","linkTarget":"_self"},{"group":"产品","text":"定价","link":"/pricing","linkTarget":"_self"},{"group":"资源","text":"文档","link":"/docs","linkTarget":"_self"},{"group":"资源","text":"博客","link":"/blog","linkTarget":"_blank"},{"group":"公司","text":"关于我们","link":"/about","linkTarget":"_self"},{"group":"公司","text":"联系我们","link":"/contact","linkTarget":"_self"}],"bgKind":"color","bgColor":"","topBorderColor":"","topBorderWidth":1,"align":"left","contentMaxWidth":1000,"paddingY":48,"paddingX":48}
```

#### 数据统计带 `stat-band`

- **分类**：基础组件
- **说明**：营销站数据统计带：通栏色带 + 标题/引导语槽 + 数字阵列（每格 = 数字原文 + 标签，空数字条目诚实不渲染；版式随主题令牌，与 section-band/site-footer 同尺同名）
- **默认尺寸**：1440 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading) |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| items | 统计条目 | list-editor | 写前读实例 |  | 每格 = 数字 + 标签，宽度自适应排带（窄屏自动折行）；数字滚动动画暂未立词（countUp 属运行时动画面，撞了再开键） |
| ↳ value | 数字 | text | 可直写 | "100+" | 原文直出（如 99.9% / 10W+ / $5M，单位量级随原文）；留空 = 该条整格不渲染（幽灵统计 = 假数字，诚实丢弃） |
| ↳ label | 标签 | text | 可直写 | "统计标签" | 数字下方的说明文字；留空 = 不渲染标签行（数字仍在） |
| bgKind | 背景 | select | 可直写 |  | 渐变底不立词（同判据：页面级渐变归主题背景层） |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透明面板感可填 rgba(…,0.5) |
| align | 内容对齐 | select | 可直写 |  | 标题/引导语的水平位置；数字格内容恒居中（数据带惯例，随 shared 口径） |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band 同尺：通栏摆放、内容居中限宽 |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"title":"用数字说话","titleFontSize":30,"lead":"一组关键数据，一眼建立信任。","leadFontSize":15,"titleColor":"","leadColor":"","items":[{"value":"120+","label":"服务客户"},{"value":"99.9%","label":"在线可用性"},{"value":"10W+","label":"累计请求"},{"value":"24h","label":"响应承诺"}],"bgKind":"color","bgColor":"","align":"center","contentMaxWidth":1000,"paddingY":56,"paddingX":48}
```

#### 品牌跑马灯 `logo-marquee`

- **分类**：基础组件
- **说明**：营销站客户/合作伙伴 logo 跑马灯：通栏色带 + 标题/引导语槽 + logo 无缝循环带（每格 = 品牌名 + 图片路径，无图落文字 wordmark，可点带链接/打开方式，无链不可点）；纯 CSS 动画，悬停可暂停
- **默认尺寸**：1440 × 340
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading) |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| items | 品牌条目 | list-editor | 写前读实例 |  | 每格 = logo 图（或品牌名 wordmark），可点带链接（契约与 image/hero-band/feature-cards 逐字同名）；带尾自动接一份无缝循环，不占配置 |
| ↳ name | 品牌名 | text | 可直写 | "品牌" | 无图时作为文字 wordmark 呈现；有图时作为 alt；与图片路径双空 = 该条整格不渲染（幽灵 logo = 假占位，诚实丢弃） |
| ↳ source | 图片路径 | text | 可直写 | "" | 与图片件 source 同口径：媒体库路径（media/…）或完整 URL；留空 = 该格落文字 wordmark |
| ↳ link | 跳转链接 | text | 可直写 | "" | 站内页填路径（如 /partners）；外链填完整地址；留空 = 该格不可点（诚实外观） |
| ↳ linkTarget | 打开方式 | select | 可直写 | "_self" |  |
| direction | 滚动方向 | select | 可直写 |  | 右滚 = 同一份 @keyframes 倒放（animation-direction:reverse），零第二套动画 |
| duration | 循环时长（秒） | number | 可直写 |  | 走完一整份 logo 带的时长；越小越快，30 = 合作带惯例节奏 |
| gap | logo 间距 | number | 可直写 |  | 落格右外边距（无缝循环的数学前提：轨道总宽恰为两份拷贝） |
| logoHeight | logo 高度 | number | 可直写 |  | 全带恒定高、宽按比例（合作墙单尺惯例）；wordmark 文字格不受影响 |
| pauseOnHover | 悬停暂停 | toggle | 可直写 |  | 鼠标移入暂停（带链接时点得到的前提）；发布产物同款类规则 |
| bgKind | 背景 | select | 可直写 |  | 渐变底不立词（同判据：页面级渐变归主题背景层） |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透明面板感可填 rgba(…,0.5) |
| align | 内容对齐 | select | 可直写 |  | 标题/引导语的水平位置；跑马灯带随内容限宽满铺 |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band 同尺：通栏摆放、内容居中限宽（跑马灯视口在限宽内） |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"title":"合作伙伴","titleFontSize":30,"lead":"","leadFontSize":15,"titleColor":"","leadColor":"","items":[{"name":"品牌 A","source":"","link":"","linkTarget":"_self"},{"name":"品牌 B","source":"","link":"","linkTarget":"_self"},{"name":"品牌 C","source":"","link":"","linkTarget":"_self"},{"name":"品牌 D","source":"","link":"","linkTarget":"_self"},{"name":"品牌 E","source":"","link":"","linkTarget":"_self"}],"direction":"left","duration":30,"gap":48,"logoHeight":44,"pauseOnHover":true,"bgKind":"color","bgColor":"","align":"center","contentMaxWidth":1000,"paddingY":48,"paddingX":48}
```

#### 客户证言墙 `testimonial-wall`

- **分类**：基础组件
- **说明**：营销站客户证言墙：通栏色带 + 标题/引导语槽 + 证言卡阵列（每卡 = 引文 + 署名者姓名/身份/头像，空引文条目诚实不渲染；版式随主题令牌，与 section-band/stat-band 同尺同名）
- **默认尺寸**：1440 × 420
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading) |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| items | 证言条目 | list-editor | 写前读实例 |  | 每卡 = 引文 + 头像/署名（格内恒左排，卡宽自适应排墙、窄屏自动折行）；星级评分暂未立词（form-rate 刻度词表，撞了再裁） |
| ↳ text | 引文 | text | 可直写 | "这里是客户的评价原文。" | 评价正文（换行按原样呈现）；留空 = 该条整卡不渲染（幽灵证言 = 假卡，诚实丢弃） |
| ↳ name | 姓名 | text | 可直写 | "署名" | 署名者姓名，引文下方；留空 = 不出姓名行 |
| ↳ role | 身份 | text | 可直写 | "" | 署名者身份/职务/公司（如「某科技公司 · 架构师」）；留空 = 不出身份行 |
| ↳ source | 头像路径 | text | 可直写 | "" | 与图片件 source 同口径：媒体库路径（media/…）或完整 URL；留空 = 不画头像（不造首字母占位盘） |
| bgKind | 背景 | select | 可直写 |  | 渐变底不立词（同判据：页面级渐变归主题背景层） |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透明面板感可填 rgba(…,0.5) |
| align | 内容对齐 | select | 可直写 |  | 标题/引导语的水平位置；证言卡内恒左排（长文阅读方向，随 shared 口径） |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band 同尺：通栏摆放、内容居中限宽 |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"title":"客户心声","titleFontSize":30,"lead":"","leadFontSize":15,"titleColor":"","leadColor":"","items":[{"text":"从接入到上线只用了一个下午，默认值和文档都很诚实，没踩到坑。","name":"王工","role":"某科技公司 · 架构师","source":""},{"text":"数据带和页脚一次就搭出来了，省掉一整天的排版返工。","name":"李小姐","role":"电商运营负责人","source":""},{"text":"遇到问题在对话里提一句就改好了，像随叫随到的前端。","name":"Kevin","role":"独立开发者","source":""}],"bgKind":"color","bgColor":"","align":"center","contentMaxWidth":1000,"paddingY":64,"paddingX":48}
```

#### 文章列表卡 `article-list-card`

- **分类**：基础组件
- **说明**：内容站博客/资讯文章列表：标题引导语槽 + 数据驱动文章卡阵列（每卡 标题/摘要/日期/标签，整卡可点带链接/打开方式，无链不可点），auto-fit 响应网格或定列
- **默认尺寸**：1440 × 520
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading) |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| items | 文章条目 | list-editor | 写前读实例 |  | 每卡 = 标题+摘要+标签/日期行，整卡可点（链接契约与 image/hero-band/feature-cards 逐字同名）；卡面图/多标签形态暂未开放（撞了再立词） |
| ↳ title | 文章标题 | text | 可直写 | "文章标题" | 留空 = 该条整张卡不渲染（幽灵卡 = 假入口，诚实丢弃） |
| ↳ excerpt | 摘要 | textarea | 可直写 | "" | 留空 = 不渲染摘要段；换行按原样呈现 |
| ↳ date | 日期 | text | 可直写 | "" | 文字原文直出（如 2026-11-03 / 3天前）；留空 = 不显示 |
| ↳ tag | 标签 | text | 可直写 | "" | 分类/标签文字（单段）；留空 = 不显示；胶囊形态暂未开放（撞了再立词） |
| ↳ link | 跳转链接 | text | 可直写 | "" | 站内详情页填路径（如 /blog/post-1）；外链填完整地址；留空 = 整卡不可点（诚实外观） |
| ↳ linkTarget | 打开方式 | select | 可直写 | "_self" |  |
| columnMode | 列模式 | select | 可直写 |  | 自动适配 = auto-fit minmax 响应网格（按卡最小宽折行）；固定列数 = 三列资讯墙类惯例 |
| columns | 列数 | number | 可直写 |  |  |
| cardMinWidth | 卡最小宽 | number | 可直写 |  | 与 feature-cards 同尺 minmax(260px,1fr)；容器越宽列自动越多 |
| gap | 卡片间距 | number | 可直写 |  |  |
| align | 标题对齐 | select | 可直写 |  | 标题/引导语位置（卡内文字恒左排 = 长文阅读方向，testimonial 同款裁决） |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band/feature-cards 同尺：通栏摆放、内容居中限宽 |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| cardBg | 卡片底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透面板感可填 rgba(…,0.5) |
| cardRadius | 卡片圆角 | number | 可直写 |  |  |
| cardPadding | 卡片内边距 | number | 可直写 |  |  |
| cardBorderColor | 卡片描边色 | color | 可直写 |  | 留空随主题令牌 var(--wc-border) |
| cardBorderWidth | 卡片描边宽 | number | 可直写 |  | 0 = 不画描边 |
| cardHoverEffect | 卡片悬停 | select | 可直写 |  | 发布产物带 CSS 类规则（同 feature-cards 词表与出码口径）；编辑画布内不响应 |

**默认配置（defaultConfig）**

```json
{"title":"最新文章","titleFontSize":30,"lead":"资讯、教程与案例。","leadFontSize":15,"titleColor":"","leadColor":"","align":"center","contentMaxWidth":1000,"paddingY":24,"paddingX":24,"columnMode":"auto","columns":3,"cardMinWidth":260,"gap":20,"cardBg":"","cardRadius":16,"cardPadding":20,"cardBorderColor":"","cardBorderWidth":1,"cardHoverEffect":"liftGlow","items":[{"title":"把网站复现成可编辑组件","excerpt":"从 DOM 终态到组件词表的映射思路与取舍。","date":"2026-11-01","tag":"产品","link":"","linkTarget":"_self"},{"title":"双轨推进的节奏","excerpt":"一次一件：反推工作站与网关编辑如何互相供词。","date":"2026-10-28","tag":"工程","link":"","linkTarget":"_self"},{"title":"三处同构纪律","excerpt":"注册、画布、导出码共用一份外观裁决的实践记录。","date":"2026-10-20","tag":"工程","link":"","linkTarget":"_self"}]}
```

#### 图片画廊网格 `gallery-grid`

- **分类**：基础组件
- **说明**：内容站图片画廊：通栏色带 + 标题/引导语槽 + 图格阵列（每格 = 图片 + 可选题注，整格可带链接/打开方式，无链不可点；auto-fit 响应网格；灯箱预览属运行时交互，走事件绑定修复通道，本件出静态终态）
- **默认尺寸**：1440 × 520
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading) |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| items | 图片条目 | list-editor | 写前读实例 |  | 每格 = 图片（+图注），整格可带入口（链接契约与 image/hero-band/feature-cards/logo-marquee 逐字同名）；格等高按 4/3 裁切；灯箱预览属运行时交互（落库后走事件绑定，非本件字段） |
| ↳ source | 图片路径 | text | 可直写 | "" | 与图片件 source 同口径：媒体库路径（media/…）或完整 URL；与图注双留空 = 该格不渲染（幽灵图格 = 假图，诚实丢弃） |
| ↳ caption | 图注 | text | 可直写 | "" | 图下说明文字（figcaption）；留空 = 不画图注行；路径留空但有图注 = 只出图注行（终态有什么画什么） |
| ↳ link | 跳转链接 | text | 可直写 | "" | 整格可点（图格→详情页/大图页）；站内填路径，外链填完整地址；留空 = 整格不可点（诚实外观） |
| ↳ linkTarget | 打开方式 | select | 可直写 | "_self" |  |
| bgKind | 背景 | select | 可直写 |  | 渐变底不立词（同判据：页面级渐变归主题背景层） |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透明面板感可填 rgba(…,0.5) |
| align | 内容对齐 | select | 可直写 |  | 标题/引导语的水平位置；图格阵列恒满宽排布（align 不下探格内） |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band 同尺：通栏摆放、内容居中限宽 |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"title":"图片精选","titleFontSize":30,"lead":"","leadFontSize":15,"titleColor":"","leadColor":"","items":[{"source":"","caption":"山间晨雾","link":"","linkTarget":"_self"},{"source":"","caption":"海岸线","link":"","linkTarget":"_self"},{"source":"","caption":"城市夜景","link":"","linkTarget":"_self"}],"bgKind":"color","bgColor":"","align":"center","contentMaxWidth":1000,"paddingY":64,"paddingX":48}
```

#### 特性清单 `check-list`

- **分类**：基础组件
- **说明**：内容站特性清单：通栏色带 + 标题/引导语槽 + 条目阵列（每条 = 一段文字，前置字形随文字原文；auto-fit 响应网格；条目不是链接 —— 入口由色带/卡片件承接）
- **默认尺寸**：1440 × 420
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  | 留空 = 不渲染标题槽 |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| lead | 引导语 | textarea | 可直写 |  | 留空 = 不渲染；换行按原样呈现 |
| leadFontSize | 引导语字号 | number | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-heading) |
| leadColor | 引导语色 | color | 可直写 |  | 留空随主题令牌 var(--wc-text-body) |
| items | 清单条目 | list-editor | 写前读实例 |  | 每条 = 一行带描边条目（格内恒左排、宽自适应排网格、窄屏自动折行）；条目不可点（特性清单是展示文字不是入口） |
| ↳ text | 条目文字 | text | 可直写 | "✓ 一条特性" | 条目原文（换行按原样呈现）；前置字形（✓/✔/✅）直接写进文字 —— 字形是文字的一部分，本件不另设图标字段；留空 = 该行不渲染（幽灵行 = 假行，诚实丢弃） |
| bgKind | 背景 | select | 可直写 |  | 渐变底不立词（同判据：页面级渐变归主题背景层） |
| bgColor | 色带底色 | color | 可直写 |  | 留空随主题令牌 var(--wc-surface)；半透明面板感可填 rgba(…,0.5) |
| align | 内容对齐 | select | 可直写 |  | 标题/引导语的水平位置；清单条目恒左排（长文阅读方向，随 shared 口径） |
| contentMaxWidth | 内容限宽 | number | 可直写 |  | 与 section-band 同尺：通栏摆放、内容居中限宽（参考站清单常收窄到 ~700 = 填这个键，不另立列数键） |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"title":"核心功能","titleFontSize":30,"lead":"","leadFontSize":15,"titleColor":"","leadColor":"","items":[{"text":"✓ 多模式截屏（全屏 / 区域 / 长截图）"},{"text":"✓ 系统级 OCR 文字识别"},{"text":"✓ 全局快捷键与历史记录"}],"bgKind":"color","bgColor":"","align":"center","contentMaxWidth":1000,"paddingY":64,"paddingX":48}
```

#### 悬浮按钮 `float-button`

- **分类**：基础组件
- **说明**：营销站悬浮动作件（悬浮咨询/客服/入口小钮）：面形圆角 + 单内容槽（文字或 emoji 原文直出）+ 链接契约（留空不可点）；画布框坐标 = 位置语义，滚动跟随属运行时行为不在本件词表
- **默认尺寸**：44 × 44
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 按钮内容 | text | 可直写 |  | 文字或 emoji 原文直出（悬浮钮的终态字形若在目标站是 SVG 图标，反推采不到字符 —— 直接在这里写字符）；留空 = 只画面壳不出字 |
| link | 跳转链接 | text | 可直写 |  | 悬浮客服/咨询通常外跳填完整地址，站内页填路径；留空 = 不可点（纯外观） |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| shape | 形状 | select | 可直写 |  |  |
| size | 按钮大小 | number | 可直写 |  |  |
| borderRadius | 圆角(圆角形状) | number | 可直写 |  |  |
| variant | 风格 | select | 可直写 |  |  |
| customBg | 自定义底色 | color | 可直写 |  | 留空用风格预设底 |
| customColor | 文字色 | color | 可直写 |  | 留空用风格预设文字色 |
| gradientEnabled | 渐变底 | toggle | 可直写 |  |  |
| gradientFrom | 渐变起色 | color | 可直写 |  |  |
| gradientTo | 渐变止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| borderColor | 描边颜色 | color | 可直写 |  | 描边风格默认用色；粗细 0 = 无描边 |
| borderWidth | 描边粗细 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| hoverEffect | 悬停效果 | select | 可直写 |  | 发布产物带 CSS transition；滚动跟随（吸底悬浮）属运行时行为，不在本件词表（event_bind 修复通道） |

**默认配置（defaultConfig）**

```json
{"text":"咨询","link":"","linkTarget":"_self","shape":"circle","size":44,"borderRadius":16,"variant":"primary","customBg":"","customColor":"","gradientEnabled":false,"gradientFrom":"#fbbf24","gradientTo":"#ef9f27","gradientDirection":"135deg","borderColor":"rgba(255,255,255,0.28)","borderWidth":0,"fontSize":16,"hoverEffect":"liftGlow"}
```

### 分类：ccat_media（3）

#### 图片 `image`

- **分类**：媒体组件
- **说明**：图片组件：支持静态资源与接口动态取图（含认证接入、全局数据源绑定）、链接跳转、题注、懒加载、悬浮放大
- **默认尺寸**：300 × 200
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| source | 图片 | file | 勿凭空造 |  | 支持上传/粘贴资源地址；接口模式下由数据源提供 |
| alt | 替代文字 | text | 可直写 |  | 图片加载失败或读屏软件朗读时使用；留空回退组件名 |
| fit | 填充模式 | select | 可直写 |  |  |
| objectPosition | 对齐位置 | select | 可直写 |  |  |
| lazyLoading | 懒加载 | toggle | 可直写 |  | 开启后图片进入视口才开始加载，长页面首屏更快 |
| caption | 题注 | text | 可直写 |  | 叠在图片底部的说明文字 |
| emptyText | 空态提示 | text | 可直写 |  | 未设置图片或加载失败时显示 |
| link | 跳转链接 | text | 可直写 |  | 填写后整张图片变为可点击链接 |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiSrcField | 图片地址字段 | text | 可直写 |  | 从响应中取图片地址的字段（支持 data.x.y 点路径）；留空依次尝试 url → src → image → imageUrl → path |
| borderRadius | 圆角 | number | 可直写 |  | 面板值 × 主题圆角基数（10）——与表单/媒体族全组同一口径 |
| bgColor | 背景色 | color | 可直写 |  | 图片未铺满时露出的底色 |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| boxShadow | 阴影 | text | 可直写 |  | 完整 CSS box-shadow 值；留空无阴影 |
| opacity | 不透明度 | number | 可直写 |  |  |
| hoverScale | 悬浮放大倍数 | number | 可直写 |  | 1 表示不放大；1.05 表示指针悬浮时放大 5% |
| hoverDuration | 悬浮动画时长 | number | 可直写 |  | 秒 |
| captionFontSize | 题注字号 | number | 可直写 |  |  |
| captionColor | 题注文字色 | color | 可直写 |  |  |
| captionBg | 题注背景 | text | 可直写 |  | 任意 CSS background 值（支持渐变）；留空为纯色兜底 |
| emptyBg | 空态底色 | color | 可直写 |  |  |
| emptyColor | 空态文字色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"source":"","alt":"","caption":"","fit":"cover","objectPosition":"center center","lazyLoading":false,"emptyText":"未设置图片","emptyBg":"","emptyColor":"","link":"","linkTarget":"_self","dataSourceId":"","dataMode":"static","apiUrl":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","authEnabled":false,"apiSrcField":"","bgColor":"#f5f5f7","borderWidth":0,"borderColor":"#d0d0d8","borderStyle":"solid","borderRadius":2,"boxShadow":"0 2px 12px rgba(0,0,0,0.08)","opacity":1,"hoverScale":1.02,"hoverDuration":0.3,"captionColor":"rgba(255,255,255,0.92)","captionBg":"rgba(0,0,0,0.40)","captionFontSize":13}
```

#### 视频 `video`

- **分类**：媒体组件
- **说明**：视频播放组件：封面图、播放控制、填充模式、题注、起播时间/音量/倍速
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| source | 视频源 | file | 勿凭空造 |  | 支持上传/粘贴资源地址；接口模式下由数据源提供 |
| poster | 封面图 | file | 勿凭空造 |  | 留空则显示视频首帧（部分浏览器显示为黑底） |
| caption | 题注 | text | 可直写 |  |  |
| link | 跳转链接 | text | 可直写 |  | 填写后整张视频变为可点击链接 |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| fit | 填充模式 | select | 可直写 |  |  |
| objectPosition | 对齐位置 | select | 可直写 |  |  |
| emptyText | 空态提示 | text | 可直写 |  | 未设置视频源时显示 |
| autoplay | 自动播放 | toggle | 可直写 |  | 浏览器策略要求自动播放必须静音，开启后会自动兜底静音（两端行为一致） |
| muted | 静音 | toggle | 可直写 |  |  |
| controls | 显示控件 | toggle | 可直写 |  |  |
| loop | 循环播放 | toggle | 可直写 |  |  |
| playsInline | 内联播放 | toggle | 可直写 |  | 移动端不自动全屏播放（建议保持开启） |
| preload | 预加载 | select | 可直写 |  |  |
| startTime | 起播时间 | number | 可直写 |  | 秒；0 表示从头播放 |
| volume | 音量 | number | 可直写 |  | 0~1；留空跟随浏览器默认 |
| playbackRate | 播放倍速 | number | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiSrcField | 视频地址字段 | text | 可直写 |  | 从响应中取视频地址的字段（支持 data.x.y 点路径）；留空依次尝试 url → src → video → videoUrl → path |
| apiPosterField | 封面地址字段 | text | 可直写 |  | 从响应中取封面图地址的字段；留空依次尝试 poster → cover → image → thumbnail |
| borderRadius | 圆角 | number | 可直写 |  | 面板值 × 主题圆角基数（10）——与表单/媒体族全组同一口径 |
| bgColor | 背景色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| boxShadow | 阴影 | text | 可直写 |  |  |
| opacity | 不透明度 | number | 可直写 |  |  |
| hoverScale | 悬浮放大倍数 | number | 可直写 |  |  |
| captionFontSize | 题注字号 | number | 可直写 |  |  |
| captionColor | 题注文字色 | color | 可直写 |  |  |
| captionBg | 题注背景 | text | 可直写 |  | 任意 CSS background 值（支持渐变）；留空为纯色兜底 |
| emptyBg | 空态底色 | color | 可直写 |  |  |
| emptyColor | 空态文字色 | color | 可直写 |  |  |

**事件**：`播放`、`暂停`、`结束`
**动作**：`播放`、`暂停`

**默认配置（defaultConfig）**

```json
{"source":"","poster":"","caption":"","autoplay":false,"muted":true,"controls":true,"loop":false,"playsInline":true,"preload":"metadata","startTime":0,"playbackRate":1,"fit":"contain","objectPosition":"center center","bgColor":"#000000","borderWidth":0,"borderColor":"#d0d0d8","borderRadius":2,"boxShadow":"0 2px 12px rgba(0,0,0,0.08)","opacity":1,"hoverScale":1.02,"hoverDuration":0.3,"captionColor":"rgba(255,255,255,0.92)","captionBg":"rgba(0,0,0,0.40)","captionFontSize":13,"emptyText":"暂无视频","emptyBg":"","emptyColor":"","link":"","linkTarget":"_self"}
```

#### 音频 `audio`

- **分类**：媒体组件
- **说明**：音频播放组件：封面/图标 + 标题副标题 + 原生播放控件，未设置音源时给出空态占位
- **默认尺寸**：360 × 68
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| source | 音频源 | text | 可直写 |  | 接口模式下由数据源提供，留空时用下方「音频地址字段」从响应里取 |
| title | 标题 | text | 可直写 |  |  |
| subtitle | 副标题 | text | 可直写 |  |  |
| cover | 封面图 | text | 可直写 |  | 填写后替代左侧图标位置 |
| showIcon | 显示图标 | toggle | 可直写 |  |  |
| icon | 图标 | select | 可直写 |  |  |
| emptyText | 空态提示 | text | 可直写 |  | 未设置音频源时显示 |
| link | 跳转链接 | text | 可直写 |  | 填写后音频组件整体变为可点击链接 |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiSrcField | 音频地址字段 | text | 可直写 |  | 从响应中取音频地址的字段（支持 data.x.y 点路径）；留空依次尝试 url → src → audio → audioUrl → path |
| apiCoverField | 封面地址字段 | text | 可直写 |  | 从响应中取封面图地址；留空依次尝试 cover → poster → image → thumbnail |
| controls | 显示控件 | toggle | 可直写 |  |  |
| autoplay | 自动播放 | toggle | 可直写 |  | 浏览器策略要求自动播放必须静音，开启后会自动兜底静音 |
| muted | 静音 | toggle | 可直写 |  |  |
| loop | 循环播放 | toggle | 可直写 |  |  |
| preload | 预加载 | select | 可直写 |  |  |
| align | 水平对齐 | select | 可直写 |  | 内容在拖动框内的水平位置 |
| bgColor | 背景色 | color | 可直写 |  |  |
| accentColor | 图标底色 | color | 可直写 |  |  |
| textColor | 标题颜色 | color | 可直写 |  |  |
| subtitleColor | 副标题颜色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  | 面板值 × 主题圆角基数（10） |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| boxShadow | 阴影 | text | 可直写 |  | 完整 CSS box-shadow 值；留空无阴影。与图片/视频同口径 |
| emptyBg | 空态底色 | color | 可直写 |  |  |
| emptyColor | 空态文字色 | color | 可直写 |  |  |
| gap | 元素间距 | number | 可直写 |  |  |
| padding | 左右内边距 | number | 可直写 |  |  |
| opacity | 不透明度 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"source":"","title":"音频标题","subtitle":"","cover":"","icon":"music_note","showIcon":true,"controls":true,"autoplay":false,"muted":false,"loop":false,"preload":"metadata","emptyText":"未设置音频","bgColor":"rgba(255,255,255,0.06)","textColor":"#E5E7EB","subtitleColor":"rgba(229,231,235,0.6)","accentColor":"#1976d2","borderWidth":0,"borderColor":"#d0d0d8","borderStyle":"solid","borderRadius":4,"gap":12,"padding":12,"align":"left","opacity":1,"boxShadow":"","emptyBg":"","emptyColor":"","dataMode":"static","dataSourceId":"","authEnabled":false,"apiSrcField":"","apiCoverField":""}
```

### 分类：ccat_shape（1）

#### 形状 `shape`

- **分类**：形状组件
- **说明**：基础形状：矩形/圆形/椭圆/线条/三角/菱形/星形/多边形/十字/虚线框，支持渐变填充、描边细节、透明度与阴影
- **默认尺寸**：200 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| shapeType | 形状类型 | select | 可直写 |  | 几何与装饰组件组共用同一份实现：同名形状在两组里画出来完全一致 |
| sides | 边数 | number | 可直写 |  | 正多边形的边数 |
| points | 角数 | number | 可直写 |  | 星形的角数 |
| innerRatio | 内径比 | number | 可直写 |  | 内顶点与外顶点半径之比：越小越尖 |
| thickness | 笔画粗细 | number | 可直写 |  | 十字的臂宽 |
| lineDirection | 线条方向 | select | 可直写 |  |  |
| dashLength | 虚线段长 | number | 可直写 |  |  |
| gapLength | 虚线间隔 | number | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开启后用渐变替代纯色填充（圆形/线条/十字以外均支持） |
| fill | 填充色 | color | 可直写 |  |  |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| stroke | 描边色 | color | 可直写 |  |  |
| strokeWidth | 描边粗细 | number | 可直写 |  |  |
| borderStyle | 描边样式 | select | 可直写 |  | 线条形状下等价于线型 |
| lineCap | 端点样式 | select | 可直写 |  |  |
| lineJoin | 转折样式 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  | 矩形/虚线框/渐变块的圆角(px) |
| opacity | 透明度 | slider | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |

**默认配置（defaultConfig）**

```json
{"shapeType":"rect","fill":"rgba(33, 150, 243, 0.3)","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","stroke":"#2196F3","strokeWidth":2,"borderStyle":"solid","borderRadius":0,"sides":6,"points":5,"innerRatio":0.4,"thickness":10,"lineDirection":"horizontal","dashLength":8,"gapLength":4,"lineCap":"","lineJoin":"","opacity":1,"shadow":"none"}
```

### 分类：ccat_layout（21）

#### 容器 `container`

- **分类**：布局组件
- **说明**：通用容器，可配置背景、边框、圆角、阴影等样式
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable/embeddable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| backgroundEnabled | 背景 | toggle | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowOffsetX | 水平偏移 | number | 可直写 |  |  |
| shadowOffsetY | 垂直偏移 | number | 可直写 |  |  |
| shadowBlur | 模糊半径 | number | 可直写 |  |  |
| shadowSpread | 扩散范围 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |
| overflow | 内容溢出 | select | 可直写 |  |  |
| showLabel | 显示标签 | toggle | 可直写 |  |  |
| labelText | 标签文字 | text | 可直写 |  |  |
| scaleFit | 随框缩放 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"backgroundEnabled":true,"backgroundColor":"rgba(255,255,255,0.05)","backgroundOpacity":100,"borderEnabled":false,"borderColor":"#3a3a5c","borderWidth":1,"borderStyle":"solid","borderRadius":8,"paddingX":16,"paddingY":16,"shadowEnabled":false,"shadowOffsetX":0,"shadowOffsetY":4,"shadowBlur":12,"shadowSpread":0,"shadowColor":"rgba(0,0,0,0.3)","overflow":"hidden","showLabel":false,"labelText":"容器","scaleFit":true}
```

#### 栅格 `grid`

- **分类**：布局组件
- **说明**：CSS Grid 栅格布局，支持多列模式、对齐、间距等完整栅格能力
- **默认尺寸**：480 × 320
- **能力**：resizable/draggable/embeddable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| columnMode | 列模式 | select | 可直写 |  |  |
| columns | 列数 | number | 可直写 |  |  |
| columnWidth | 列宽 (px) | number | 可直写 |  |  |
| columnMinWidth | 最小列宽 (px) | number | 可直写 |  |  |
| rowMode | 行模式 | select | 可直写 |  |  |
| rows | 行数 | number | 可直写 |  |  |
| rowHeight | 行高 (px) | number | 可直写 |  |  |
| columnGap | 列间距 | number | 可直写 |  |  |
| rowGap | 行间距 | number | 可直写 |  |  |
| justifyItems | 单元格水平对齐 | select | 可直写 |  |  |
| alignItems | 单元格垂直对齐 | select | 可直写 |  |  |
| justifyContent | 整体水平对齐 | select | 可直写 |  |  |
| alignContent | 整体垂直对齐 | select | 可直写 |  |  |
| showLines | 显示网格线 | toggle | 可直写 |  |  |
| lineColor | 线条颜色 | color | 可直写 |  |  |
| lineStyle | 线条样式 | select | 可直写 |  |  |
| lineWidth | 线条粗细 | number | 可直写 |  |  |
| showCellBg | 单元格背景 | toggle | 可直写 |  |  |
| cellBg | 单元格背景色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| overflow | 内容溢出 | select | 可直写 |  |  |
| backgroundEnabled | 背景 | toggle | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowOffsetX | 水平偏移 | number | 可直写 |  |  |
| shadowOffsetY | 垂直偏移 | number | 可直写 |  |  |
| shadowBlur | 模糊半径 | number | 可直写 |  |  |
| shadowSpread | 扩散范围 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"columnMode":"equal","columns":3,"columnWidth":120,"columnMinWidth":100,"rowMode":"equal","rows":2,"rowHeight":80,"columnGap":8,"rowGap":8,"justifyItems":"stretch","alignItems":"stretch","justifyContent":"start","alignContent":"start","showLines":true,"lineColor":"rgba(255,255,255,0.15)","lineStyle":"dashed","lineWidth":1,"showCellBg":false,"cellBg":"rgba(255,255,255,0.02)","backgroundEnabled":false,"backgroundColor":"rgba(255,255,255,0.03)","backgroundOpacity":100,"borderEnabled":false,"borderColor":"rgba(255,255,255,0.1)","borderWidth":1,"borderStyle":"solid","borderRadius":0,"paddingX":0,"paddingY":0,"shadowEnabled":false,"shadowOffsetX":0,"shadowOffsetY":4,"shadowBlur":12,"shadowSpread":0,"shadowColor":"rgba(0,0,0,0.3)","overflow":"hidden"}
```

#### 分栏 `columns`

- **分类**：布局组件
- **说明**：水平分栏布局，每栏可独立设置宽度（比例/固定/自适应），支持垂直对齐
- **默认尺寸**：480 × 240
- **能力**：resizable/draggable/embeddable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| count | 栏数 | number | 可直写 |  |  |
| gap | 栏间距 | number | 可直写 |  |  |
| alignItems | 垂直对齐 | select | 可直写 |  |  |
| col1Type | 第 1 栏 | select | 可直写 |  |  |
| col1Value | 第 1 栏数值 | number | 可直写 |  |  |
| col2Type | 第 2 栏 | select | 可直写 |  |  |
| col2Value | 第 2 栏数值 | number | 可直写 |  |  |
| col3Type | 第 3 栏 | select | 可直写 |  |  |
| col3Value | 第 3 栏数值 | number | 可直写 |  |  |
| col4Type | 第 4 栏 | select | 可直写 |  |  |
| col4Value | 第 4 栏数值 | number | 可直写 |  |  |
| col5Type | 第 5 栏 | select | 可直写 |  |  |
| col5Value | 第 5 栏数值 | number | 可直写 |  |  |
| col6Type | 第 6 栏 | select | 可直写 |  |  |
| col6Value | 第 6 栏数值 | number | 可直写 |  |  |
| showLines | 显示栏线 | toggle | 可直写 |  |  |
| lineColor | 栏线颜色 | color | 可直写 |  |  |
| lineStyle | 栏线样式 | select | 可直写 |  |  |
| lineWidth | 栏线粗细 | number | 可直写 |  |  |
| showCellBg | 栏背景 | toggle | 可直写 |  |  |
| cellBg | 栏背景色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| overflow | 内容溢出 | select | 可直写 |  |  |
| backgroundEnabled | 背景 | toggle | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowOffsetX | 水平偏移 | number | 可直写 |  |  |
| shadowOffsetY | 垂直偏移 | number | 可直写 |  |  |
| shadowBlur | 模糊半径 | number | 可直写 |  |  |
| shadowSpread | 扩散范围 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"count":3,"gap":12,"alignItems":"stretch","col1Type":"fr","col1Value":1,"col2Type":"fr","col2Value":1,"col3Type":"fr","col3Value":1,"col4Type":"fr","col4Value":1,"col5Type":"fr","col5Value":1,"col6Type":"fr","col6Value":1,"showLines":true,"lineColor":"rgba(255,255,255,0.12)","lineStyle":"dashed","lineWidth":1,"showCellBg":false,"cellBg":"rgba(255,255,255,0.03)","backgroundEnabled":false,"backgroundColor":"rgba(255,255,255,0.02)","backgroundOpacity":100,"borderEnabled":false,"borderColor":"rgba(255,255,255,0.1)","borderWidth":1,"borderStyle":"solid","borderRadius":0,"paddingX":0,"paddingY":0,"shadowEnabled":false,"shadowOffsetX":0,"shadowOffsetY":4,"shadowBlur":12,"shadowSpread":0,"shadowColor":"rgba(0,0,0,0.3)","overflow":"hidden"}
```

#### 水平导航栏 `navbar-horizontal`

- **分类**：布局组件
- **说明**：顶部/底部水平导航栏，支持下拉子菜单、下划线高亮、图标、毛玻璃等
- **默认尺寸**：800 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| horizontalAlign | 水平对齐 | select | 可直写 |  |  |
| itemTextAlign | 菜单项文字对齐 | select | 可直写 |  |  |
| menuItems | 菜单项 | menu-items | 写前读实例 |  |  |
| menuColor | 菜单颜色 | color | 可直写 |  |  |
| menuActiveColor | 高亮颜色 | color | 可直写 |  |  |
| menuFontSize | 菜单字号 | number | 可直写 |  |  |
| menuFontWeight | 菜单字重 | select | 可直写 |  |  |
| menuActiveWeight | 高亮字重 | select | 可直写 |  |  |
| menuGap | 菜单项间距 | number | 可直写 |  |  |
| itemIconSize | 图标大小 | number | 可直写 |  |  |
| itemPaddingX | 水平内边距 | number | 可直写 |  |  |
| itemPaddingY | 垂直内边距 | number | 可直写 |  |  |
| itemRadius | 圆角 | number | 可直写 |  |  |
| itemMinWidth | 最小宽度 | number | 可直写 |  |  |
| itemBgEnabled | 菜单项背景 | toggle | 可直写 |  |  |
| itemActiveBg | 高亮背景色 | color | 可直写 |  |  |
| indicatorEnabled | 下划线指示 | toggle | 可直写 |  |  |
| indicatorColor | 下划线颜色 | color | 可直写 |  |  |
| indicatorWidth | 下划线粗细 | number | 可直写 |  |  |
| dividerEnabled | 分割线 | toggle | 可直写 |  |  |
| dividerColor | 分割线颜色 | color | 可直写 |  |  |
| dividerWidth | 分割线粗细 | number | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| blurEnabled | 毛玻璃效果 | toggle | 可直写 |  |  |
| blurAmount | 模糊强度 | number | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| overflow | 内容溢出 | select | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowOffsetX | 水平偏移 | number | 可直写 |  |  |
| shadowOffsetY | 垂直偏移 | number | 可直写 |  |  |
| shadowBlur | 模糊半径 | number | 可直写 |  |  |
| shadowSpread | 扩散范围 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"horizontalAlign":"center","itemTextAlign":"center","menuItems":"[\n  { \"label\": \"首页\" },\n  { \"label\": \"产品\", \"children\": [\n    { \"label\": \"产品 A\" },\n    { \"label\": \"产品 B\" }\n  ]},\n  { \"label\": \"方案\" },\n  { \"label\": \"关于\" }\n]","menuColor":"rgba(255,255,255,0.85)","menuFontSize":14,"menuFontWeight":"normal","menuActiveColor":"#FF9800","menuActiveWeight":"600","activeKey":"0","menuGap":24,"itemIconSize":16,"itemPaddingX":16,"itemPaddingY":8,"itemRadius":6,"itemMinWidth":0,"itemBgEnabled":false,"itemActiveBg":"rgba(255,152,0,0.15)","indicatorEnabled":true,"indicatorColor":"","indicatorWidth":2,"dividerEnabled":false,"dividerColor":"rgba(255,255,255,0.1)","dividerWidth":1,"backgroundColor":"rgba(20,20,40,0.95)","backgroundOpacity":100,"blurEnabled":false,"blurAmount":12,"paddingX":16,"paddingY":0,"borderEnabled":false,"borderColor":"rgba(255,255,255,0.1)","borderWidth":1,"borderStyle":"solid","borderRadius":0,"shadowEnabled":false,"shadowOffsetX":0,"shadowOffsetY":2,"shadowBlur":8,"shadowSpread":0,"shadowColor":"rgba(0,0,0,0.3)","overflow":"visible"}
```

#### 侧边栏菜单 `sidebar-menu`

- **分类**：布局组件
- **说明**：垂直侧边栏菜单，支持多级展开折叠、层级缩进、左侧指示线、分割线等
- **默认尺寸**：240 × 480
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| verticalAlign | 垂直分布 | select | 可直写 |  |  |
| menuItems | 菜单项 | menu-items | 写前读实例 |  |  |
| menuColor | 菜单颜色 | color | 可直写 |  |  |
| menuActiveColor | 高亮颜色 | color | 可直写 |  |  |
| menuFontSize | 菜单字号 | number | 可直写 |  |  |
| menuFontWeight | 菜单字重 | select | 可直写 |  |  |
| menuActiveWeight | 高亮字重 | select | 可直写 |  |  |
| menuGap | 菜单项间距 | number | 可直写 |  |  |
| itemHeight | 菜单项高度 | number | 可直写 |  |  |
| itemIconSize | 图标大小 | number | 可直写 |  |  |
| itemIndent | 子菜单缩进 | number | 可直写 |  |  |
| itemBgEnabled | 菜单项背景 | toggle | 可直写 |  |  |
| itemActiveBg | 高亮背景色 | color | 可直写 |  |  |
| itemPaddingX | 水平内边距 | number | 可直写 |  |  |
| itemPaddingY | 垂直内边距 | number | 可直写 |  |  |
| itemRadius | 圆角 | number | 可直写 |  |  |
| indicatorEnabled | 左侧指示线 | toggle | 可直写 |  |  |
| indicatorColor | 指示线颜色 | color | 可直写 |  |  |
| indicatorWidth | 指示线粗细 | number | 可直写 |  |  |
| dividerEnabled | 分割线 | toggle | 可直写 |  |  |
| dividerColor | 分割线颜色 | color | 可直写 |  |  |
| dividerWidth | 分割线粗细 | number | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| blurEnabled | 毛玻璃效果 | toggle | 可直写 |  |  |
| blurAmount | 模糊强度 | number | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| overflow | 内容溢出 | select | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowOffsetX | 水平偏移 | number | 可直写 |  |  |
| shadowOffsetY | 垂直偏移 | number | 可直写 |  |  |
| shadowBlur | 模糊半径 | number | 可直写 |  |  |
| shadowSpread | 扩散范围 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"verticalAlign":"flex-start","menuItems":"[\n  { \"label\": \"仪表盘\", \"children\": [\n    { \"label\": \"总览\" },\n    { \"label\": \"分析\" }\n  ]},\n  { \"label\": \"用户管理\" },\n  { \"label\": \"订单管理\", \"children\": [\n    { \"label\": \"全部订单\" },\n    { \"label\": \"待处理\" },\n    { \"label\": \"已完成\" }\n  ]},\n  { \"label\": \"设置\" }\n]","menuColor":"rgba(255,255,255,0.85)","menuFontSize":14,"menuFontWeight":"normal","menuActiveColor":"#FF9800","menuActiveWeight":"600","activeKey":"0","menuGap":4,"itemHeight":40,"itemIconSize":16,"itemIndent":24,"itemBgEnabled":true,"itemActiveBg":"rgba(255,152,0,0.15)","itemPaddingX":12,"itemPaddingY":6,"itemRadius":6,"indicatorEnabled":false,"indicatorColor":"","indicatorWidth":3,"dividerEnabled":false,"dividerColor":"rgba(255,255,255,0.1)","dividerWidth":1,"backgroundColor":"rgba(30,30,50,0.9)","backgroundOpacity":100,"blurEnabled":false,"blurAmount":12,"paddingX":8,"paddingY":8,"borderEnabled":false,"borderColor":"rgba(255,255,255,0.1)","borderWidth":1,"borderStyle":"solid","borderRadius":8,"shadowEnabled":false,"shadowOffsetX":0,"shadowOffsetY":4,"shadowBlur":12,"shadowSpread":0,"shadowColor":"rgba(0,0,0,0.3)","overflow":"auto"}
```

#### 标签页 `tabs`

- **分类**：布局组件
- **说明**：标签页组件，支持多标签切换内容，4种形态+4个方向，内容区可嵌入任意组件
- **默认尺寸**：480 × 320
- **能力**：resizable/draggable/embeddable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| tabs | 标签列表 | tab-editor | 写前读实例 |  |  |
| tabPosition | 标签位置 | select | 可直写 |  |  |
| variant | 标签样式 | select | 可直写 |  |  |
| tabSize | 标签尺寸 | select | 可直写 |  |  |
| tabGap | 标签间距 | number | 可直写 |  |  |
| tabColor | 标签文字色 | color | 可直写 |  |  |
| activeTabColor | 激活文字色 | color | 可直写 |  |  |
| tabBg | 标签背景色 | color | 可直写 |  |  |
| activeTabBg | 激活背景色 | color | 可直写 |  |  |
| indicatorColor | 指示线/填充色 | color | 可直写 |  |  |
| indicatorWidth | 指示线粗细 | number | 可直写 |  |  |
| contentBgEnabled | 内容背景 | toggle | 可直写 |  |  |
| contentBg | 背景色 | color | 可直写 |  |  |
| contentBorderEnabled | 内容边框 | toggle | 可直写 |  |  |
| contentBorderColor | 边框颜色 | color | 可直写 |  |  |
| contentBorderWidth | 边框宽度 | number | 可直写 |  |  |
| contentPaddingX | 水平内边距 | number | 可直写 |  |  |
| contentPaddingY | 垂直内边距 | number | 可直写 |  |  |
| contentRadius | 圆角 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"tabs":"[{\"id\":\"tab-0\",\"label\":\"标签 1\"},{\"id\":\"tab-1\",\"label\":\"标签 2\"},{\"id\":\"tab-2\",\"label\":\"标签 3\"}]","activeTabId":"tab-0","tabPosition":"top","variant":"underline","tabSize":"medium","tabGap":4,"tabBg":"transparent","tabColor":"rgba(255,255,255,0.7)","activeTabBg":"rgba(255,255,255,0.08)","activeTabColor":"#ffffff","indicatorColor":"#FF9800","indicatorWidth":2,"contentBgEnabled":true,"contentBg":"rgba(255,255,255,0.02)","contentBorderEnabled":true,"contentBorderColor":"rgba(255,255,255,0.1)","contentBorderWidth":1,"contentPaddingX":16,"contentPaddingY":16,"contentRadius":8}
```

#### 间距 `space`

- **分类**：布局组件
- **说明**：间距组件，支持空白留白和分隔线两种类型；分隔线支持水平/垂直方向和可选标签文字
- **默认尺寸**：400 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| type | 类型 | select | 可直写 |  |  |
| bgEnabled | 背景色 | toggle | 可直写 |  |  |
| bgColor | 背景颜色 | color | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| radius | 圆角 | number | 可直写 |  |  |
| showPlaceholder | 显示占位 | toggle | 可直写 |  |  |
| placeholderText | 占位文字 | text | 可直写 |  |  |
| placeholderColor | 文字颜色 | color | 可直写 |  |  |
| placeholderFontSize | 文字字号 | number | 可直写 |  |  |
| placeholderBgColor | 占位背景色 | color | 可直写 |  |  |
| orientation | 方向 | select | 可直写 |  |  |
| label | 标签文字 | text | 可直写 |  |  |
| labelAlign | 标签对齐 | select | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  |  |
| labelFontSize | 标签字号 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"type":"blank","bgEnabled":false,"bgColor":"rgba(255,255,255,0.04)","borderEnabled":false,"borderStyle":"dashed","borderColor":"rgba(255,255,255,0.15)","borderWidth":1,"radius":0,"showPlaceholder":false,"placeholderText":"间距","placeholderColor":"rgba(255,255,255,0.3)","placeholderFontSize":12,"placeholderBgColor":"rgba(255,255,255,0.08)","orientation":"horizontal","label":"","labelAlign":"center","labelColor":"rgba(255,255,255,0.5)","labelFontSize":12}
```

#### 卡片 `card`

- **分类**：布局组件
- **说明**：内容卡片，支持标题、副标题、正文、图片、圆角、阴影等样式
- **默认尺寸**：320 × 360
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  |  |
| subtitle | 副标题 | text | 可直写 |  |  |
| content | 正文 | textarea | 可直写 |  |  |
| titleIcon | 标题图标 | icon-picker | 照抄实例 |  |  |
| gap | 元素间距 | number | 可直写 |  |  |
| contentVerticalAlign | 垂直对齐 | select | 可直写 |  |  |
| textAlign | 文字对齐 | select | 可直写 |  |  |
| titleLineClamp | 标题行数限制 | number | 可直写 |  | 0=不限制 |
| contentOverflow | 正文溢出 | select | 可直写 |  |  |
| contentBgEnabled | 内容区背景 | toggle | 可直写 |  |  |
| contentBgColor | 背景颜色 | color | 可直写 |  |  |
| dividerEnabled | 分隔线 | toggle | 可直写 |  |  |
| dividerStyle | 分隔线样式 | select | 可直写 |  |  |
| dividerColor | 分隔线颜色 | color | 可直写 |  |  |
| imageSource | 图片地址 | text | 可直写 |  |  |
| imagePosition | 图片位置 | select | 可直写 |  |  |
| imageHeight | 图片高度 | number | 可直写 |  |  |
| imageRadius | 图片圆角 | number | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| padding | 内边距 | number | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowOffsetX | 水平偏移 | number | 可直写 |  |  |
| shadowOffsetY | 垂直偏移 | number | 可直写 |  |  |
| shadowBlur | 阴影模糊 | number | 可直写 |  |  |
| shadowSpread | 阴影扩展 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| titleFontWeight | 标题字重 | select | 可直写 |  |  |
| subtitleColor | 副标题颜色 | color | 可直写 |  |  |
| subtitleFontSize | 副标题字号 | number | 可直写 |  |  |
| contentColor | 正文颜色 | color | 可直写 |  |  |
| contentFontSize | 正文字号 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"title":"卡片标题","subtitle":"副标题","content":"这里是卡片正文内容，可以放置描述信息。","titleIcon":"","titleFontWeight":"bold","gap":6,"contentVerticalAlign":"top","titleLineClamp":0,"contentOverflow":"hidden","contentBgEnabled":false,"contentBgColor":"rgba(255,255,255,0.06)","dividerEnabled":false,"dividerColor":"rgba(255,255,255,0.12)","dividerStyle":"solid","imageSource":"","imagePosition":"top","imageHeight":120,"imageRadius":0,"backgroundColor":"rgba(40,40,60,0.8)","backgroundOpacity":100,"titleColor":"#ffffff","titleFontSize":16,"subtitleColor":"rgba(255,255,255,0.55)","subtitleFontSize":12,"contentColor":"rgba(255,255,255,0.75)","contentFontSize":13,"padding":16,"borderRadius":12,"borderEnabled":false,"borderStyle":"solid","borderColor":"rgba(255,255,255,0.12)","borderWidth":1,"shadowEnabled":true,"shadowOffsetX":0,"shadowOffsetY":4,"shadowBlur":16,"shadowSpread":0,"shadowColor":"rgba(0,0,0,0.4)","textAlign":"left"}
```

#### 内容面板 `content-panel`

- **分类**：布局组件
- **说明**：与侧边栏菜单配套的内容区组件，菜单项绑定面板后可在同视图内切换内容，无需跨页面跳转
- **默认尺寸**：600 × 400
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| panes | 面板列表 | pane-editor | 写前读实例 |  |  |
| activePaneId | 默认激活面板 | select | 可直写 |  | 页面加载时默认显示的面板，可在面板列表中点击切换 |
| animationEnabled | 切换动画 | toggle | 可直写 |  |  |
| animationType | 动画类型 | select | 可直写 |  |  |
| dataMode | 数据模式 | select | 可直写 |  | 静态：直接编辑面板内容；API：从接口拉取数据，面板内容中可用 {字段名} 插值 |
| apiUrl | API 地址 | text | 可直写 |  |  |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取 |
| apiDataPath | 数据路径 | text | 可直写 |  | 从 JSON 响应中取值的路径，如 data.metrics 或 result |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后自动从认证组件读取 Token 并注入 Authorization header |
| contentBg | 内容背景色 | color | 可直写 |  |  |
| contentColor | 内容文字色 | color | 可直写 |  |  |
| contentFontSize | 内容字号 | number | 可直写 |  |  |
| contentLineHeight | 内容行高 | number | 可直写 |  |  |
| contentPaddingX | 内容水平内边距 | number | 可直写 |  |  |
| contentPaddingY | 内容垂直内边距 | number | 可直写 |  |  |
| backgroundEnabled | 启用背景 | toggle | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| backgroundOpacity | 背景透明度 | slider | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 容器水平内边距 | number | 可直写 |  |  |
| paddingY | 容器垂直内边距 | number | 可直写 |  |  |
| overflow | 内容溢出 | select | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowOffsetX | 水平偏移 | number | 可直写 |  |  |
| shadowOffsetY | 垂直偏移 | number | 可直写 |  |  |
| shadowBlur | 模糊半径 | number | 可直写 |  |  |
| shadowSpread | 扩散范围 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"panes":"[\n  { \"id\": \"pane-1\", \"name\": \"面板 1\", \"content\": \"面板 1 的内容，可以放置文字、描述等。\", \"bgColor\": null },\n  { \"id\": \"pane-2\", \"name\": \"面板 2\", \"content\": \"面板 2 的内容。\", \"bgColor\": null },\n  { \"id\": \"pane-3\", \"name\": \"面板 3\", \"content\": \"面板 3 的内容。\", \"bgColor\": null }\n]","activePaneId":"pane-1","dataMode":"static","apiUrl":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","authEnabled":false,"contentBg":"transparent","contentColor":"rgba(255,255,255,0.85)","contentFontSize":14,"contentLineHeight":1.6,"contentPaddingX":12,"contentPaddingY":12,"animationEnabled":true,"animationType":"fade","backgroundColor":"rgba(30,30,50,0.6)","backgroundOpacity":100,"backgroundEnabled":true,"borderEnabled":false,"borderColor":"rgba(255,255,255,0.12)","borderWidth":1,"borderStyle":"solid","borderRadius":0,"paddingX":16,"paddingY":16,"shadowEnabled":false,"shadowOffsetX":0,"shadowOffsetY":4,"shadowBlur":12,"shadowSpread":0,"shadowColor":"rgba(0,0,0,0.3)","overflow":"hidden"}
```

#### 弹出框 `content-modal`

- **分类**：布局组件
- **说明**：弹出框/Modal 组件，为链接、按钮或事件绑定弹出框内容，点击触发弹出
- **默认尺寸**：480 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| modals | 弹出框列表 | pane-editor | 写前读实例 |  |  |
| modalStyle | 类型 | select | 可直写 |  |  |
| modalWidth | 弹出宽度 | number | 可直写 |  |  |
| modalMaxHeight | 最大高度(%) | number | 可直写 |  |  |
| okText | 确认按钮文案 | text | 可直写 |  |  |
| okButtonColor | 确认按钮颜色 | color | 可直写 |  |  |
| cancelText | 取消按钮文案 | text | 可直写 |  |  |
| cancelButtonColor | 取消按钮颜色 | color | 可直写 |  |  |
| formFields | 表单字段 | list-editor | 写前读实例 |  | 逐条添加：字段名（英文，提交用）+ 显示标签 + 控件类型 |
| ↳ name | 字段名 | text | 可直写 |  |  |
| ↳ label | 显示标签 | text | 可直写 |  |  |
| ↳ type | 控件类型 | select | 可直写 | "text" |  |
| ↳ placeholder | 占位提示 | text | 可直写 |  |  |
| ↳ options | 候选值 | textarea | 可直写 |  |  |
| ↳ required | 必填 | toggle | 可直写 |  |  |
| overlayColor | 遮罩颜色 | color | 可直写 |  |  |
| overlayBlur | 遮罩模糊 | toggle | 可直写 |  |  |
| overlayBlurAmount | 模糊强度 | number | 可直写 |  |  |
| closeOnClick | 点击遮罩关闭 | toggle | 可直写 |  |  |
| showCloseButton | 关闭按钮 | toggle | 可直写 |  |  |
| animationEnabled | 弹出动画 | toggle | 可直写 |  |  |
| containerColor | 容器文字色 | color | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| contentColor | 内容文字色 | color | 可直写 |  |  |
| contentFontSize | 内容字号 | number | 可直写 |  |  |
| contentLineHeight | 内容行高 | number | 可直写 |  |  |
| containerBg | 容器背景色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowBlur | 阴影模糊 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"modals":"[\n  { \"id\": \"modal-1\", \"name\": \"弹出框 1\", \"title\": \"弹出标题\", \"content\": \"这里是弹出框内容，可以放置说明文字、表单或提示信息。\", \"bgColor\": null }\n]","modalStyle":"info","modalWidth":480,"modalMaxHeight":80,"okText":"确定","cancelText":"取消","okButtonColor":"#4f9eff","cancelButtonColor":"#666666","formFields":"[\n  { \"name\": \"username\", \"label\": \"用户名\", \"type\": \"text\", \"placeholder\": \"请输入用户名\", \"required\": true }\n]","overlayColor":"rgba(0,0,0,0.6)","overlayBlur":false,"overlayBlurAmount":4,"closeOnClick":true,"showCloseButton":true,"animationEnabled":true,"containerBg":"rgba(40,40,60,0.95)","containerColor":"#ffffff","titleColor":"#ffffff","titleFontSize":18,"contentColor":"rgba(255,255,255,0.85)","contentFontSize":14,"contentLineHeight":1.6,"borderRadius":12,"paddingX":24,"paddingY":24,"borderEnabled":false,"borderColor":"rgba(255,255,255,0.12)","borderWidth":1,"borderStyle":"solid","shadowEnabled":true,"shadowBlur":40,"shadowColor":"rgba(0,0,0,0.5)"}
```

#### 抽屉 `content-drawer`

- **分类**：布局组件
- **说明**：抽屉/Drawer 组件，从四个边（上/下/左/右）滑动出现，为链接、按钮或事件绑定内容，点击触发弹出
- **默认尺寸**：320 × 480
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| modals | 抽屉列表 | pane-editor | 写前读实例 |  |  |
| modalStyle | 类型 | select | 可直写 |  |  |
| direction | 弹出方向 | select | 可直写 |  |  |
| drawerWidth | 宽度（水平方向） | number | 可直写 |  |  |
| drawerHeight | 高度（垂直方向） | number | 可直写 |  |  |
| okText | 确认按钮文案 | text | 可直写 |  |  |
| okButtonColor | 确认按钮颜色 | color | 可直写 |  |  |
| cancelText | 取消按钮文案 | text | 可直写 |  |  |
| cancelButtonColor | 取消按钮颜色 | color | 可直写 |  |  |
| formFields | 表单字段 | list-editor | 写前读实例 |  | 逐条添加：字段名（英文，提交用）+ 显示标签 + 控件类型 |
| ↳ name | 字段名 | text | 可直写 |  |  |
| ↳ label | 显示标签 | text | 可直写 |  |  |
| ↳ type | 控件类型 | select | 可直写 | "text" |  |
| ↳ placeholder | 占位提示 | text | 可直写 |  |  |
| ↳ options | 候选值 | textarea | 可直写 |  |  |
| ↳ required | 必填 | toggle | 可直写 |  |  |
| overlayColor | 遮罩颜色 | color | 可直写 |  |  |
| overlayBlur | 遮罩模糊 | toggle | 可直写 |  |  |
| overlayBlurAmount | 模糊强度 | number | 可直写 |  |  |
| closeOnClick | 点击遮罩关闭 | toggle | 可直写 |  |  |
| showCloseButton | 关闭按钮 | toggle | 可直写 |  |  |
| animationEnabled | 滑动动画 | toggle | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| containerColor | 容器文字色 | color | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| contentColor | 内容文字色 | color | 可直写 |  |  |
| contentFontSize | 内容字号 | number | 可直写 |  |  |
| contentLineHeight | 内容行高 | number | 可直写 |  |  |
| containerBg | 容器背景色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| shadowEnabled | 阴影 | toggle | 可直写 |  |  |
| shadowBlur | 阴影模糊 | number | 可直写 |  |  |
| shadowColor | 阴影颜色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"modals":"[\n  { \"id\": \"drawer-1\", \"name\": \"抽屉 1\", \"title\": \"抽屉标题\", \"content\": \"这里是抽屉内容，可以放置说明文字、表单或提示信息。\", \"bgColor\": null }\n]","modalStyle":"info","direction":"right","drawerWidth":380,"drawerHeight":400,"okText":"确定","cancelText":"取消","okButtonColor":"#4f9eff","cancelButtonColor":"#666666","formFields":"[\n  { \"name\": \"username\", \"label\": \"用户名\", \"type\": \"text\", \"placeholder\": \"请输入用户名\", \"required\": true }\n]","overlayColor":"rgba(0,0,0,0.6)","overlayBlur":false,"overlayBlurAmount":4,"closeOnClick":true,"showCloseButton":true,"animationEnabled":true,"animationDuration":300,"containerBg":"rgba(40,40,60,0.95)","containerColor":"#ffffff","titleColor":"#ffffff","titleFontSize":18,"contentColor":"rgba(255,255,255,0.85)","contentFontSize":14,"contentLineHeight":1.6,"borderRadius":12,"paddingX":24,"paddingY":24,"borderEnabled":false,"borderColor":"rgba(255,255,255,0.12)","borderWidth":1,"borderStyle":"solid","shadowEnabled":true,"shadowBlur":40,"shadowColor":"rgba(0,0,0,0.5)"}
```

#### 折叠面板 `accordion`

- **分类**：布局组件
- **说明**：可展开/折叠的内容面板，支持手风琴模式和自定义样式
- **默认尺寸**：360 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| items | 面板列表 | list-editor | 写前读实例 |  | 每个条目 = 一个可展开/折叠的面板；icon 可选（material 图标名 / 图片链接 / emoji） |
| ↳ title | 面板标题 | text | 可直写 | "新面板" |  |
| ↳ content | 面板内容 | text | 可直写 | "" |  |
| ↳ icon | 图标 | icon-picker | 照抄实例 | "" | 点右侧图标按钮选择：内置图标 / 自定义图标 / emoji |
| ↳ iconColor | 图标颜色 | color | 可直写 | "" | 可选：单独设置该面板图标的颜色 |
| accordionMode | 手风琴模式 | toggle | 可直写 |  | 开启时同一时间只能展开一个面板 |
| defaultExpandFirst | 默认展开第一个 | toggle | 可直写 |  |  |
| headerBgColor | 头部背景色 | color | 可直写 |  |  |
| headerColor | 头部文字色 | color | 可直写 |  |  |
| headerFontSize | 头部字号 | number | 可直写 |  |  |
| itemIconSize | 图标尺寸 | number | 可直写 |  | 面板图标的独立尺寸，不受标题字号影响 |
| headerFontWeight | 头部字重 | select | 可直写 |  |  |
| headerHeight | 头部高度 | number | 可直写 |  |  |
| contentBgColor | 内容背景色 | color | 可直写 |  |  |
| contentColor | 内容文字色 | color | 可直写 |  |  |
| contentFontSize | 内容字号 | number | 可直写 |  |  |
| contentPadding | 内容内边距 | number | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| gap | 面板间距 | number | 可直写 |  |  |
| scaleFit | 随框缩放 | toggle | 可直写 |  | 开启后头部/内容字号与间距随组件框等比例缩放 |

**默认配置（defaultConfig）**

```json
{"items":[{"title":"面板一","content":"这是面板一的内容。","icon":"widgets"},{"title":"面板二","content":"这是面板二的内容。","icon":"settings"},{"title":"面板三","content":"这是面板三的内容。","icon":"info"}],"accordionMode":true,"defaultExpandFirst":true,"headerBgColor":"rgba(255,255,255,0.06)","headerColor":"#e0e0e0","headerFontSize":14,"headerFontWeight":"medium","headerHeight":44,"itemIconSize":16,"contentBgColor":"rgba(0,0,0,0.15)","contentColor":"rgba(255,255,255,0.7)","contentFontSize":13,"contentPadding":12,"borderEnabled":true,"borderColor":"rgba(255,255,255,0.1)","borderWidth":1,"borderRadius":6,"gap":8,"scaleFit":true}
```

#### 轮播 `carousel`

- **分类**：布局组件
- **说明**：幻灯片轮播组件，支持自动播放、左右箭头、指示点、淡入淡出/滑动切换
- **默认尺寸**：600 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| slides | 幻灯片数据 | list-editor | 写前读实例 |  | 逐条添加幻灯片，填写标题、描述、图片地址、背景色和图标即可；切换「接口读取」时由接口响应驱动 |
| ↳ title | 标题 | text | 可直写 |  |  |
| ↳ description | 描述 | textarea | 可直写 |  |  |
| ↳ imageUrl | 图片地址 | text | 可直写 |  |  |
| ↳ bgColor | 背景色 | color | 可直写 |  |  |
| ↳ icon | 图标 | icon-picker | 照抄实例 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| autoplay | 自动播放 | toggle | 可直写 |  |  |
| interval | 切换间隔(ms) | number | 可直写 |  |  |
| showArrows | 显示箭头 | toggle | 可直写 |  |  |
| showDots | 显示指示点 | toggle | 可直写 |  |  |
| transition | 切换动画 | select | 可直写 |  |  |
| arrowColor | 箭头颜色 | color | 可直写 |  |  |
| dotColor | 指示点颜色 | color | 可直写 |  |  |
| dotActiveColor | 激活点颜色 | color | 可直写 |  |  |
| titleColor | 标题色 | color | 可直写 |  |  |
| descColor | 描述色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| descFontSize | 描述字号 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| objectFit | 图片填充 | select | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"slides":[{"title":"轮播一","description":"这是第一张幻灯片的内容描述。","imageUrl":"","bgColor":"rgba(255,152,0,0.15)","icon":"auto_awesome"},{"title":"轮播二","description":"这是第二张幻灯片的内容描述。","imageUrl":"","bgColor":"rgba(33,150,243,0.15)","icon":"speed"},{"title":"轮播三","description":"这是第三张幻灯片的内容描述。","imageUrl":"","bgColor":"rgba(76,175,80,0.15)","icon":"whatshot"}],"autoplay":true,"interval":4000,"showArrows":true,"showDots":true,"transition":"slide","arrowColor":"rgba(255,255,255,0.8)","dotColor":"rgba(255,255,255,0.3)","dotActiveColor":"#ffffff","titleColor":"#1a1a2e","titleFontSize":22,"descColor":"#4a4a5e","descFontSize":14,"borderRadius":8,"objectFit":"cover"}
```

#### 列表 `list`

- **分类**：布局组件
- **说明**：通用列表组件，支持图标/头像、副标题、徽章、分隔线、水平/垂直布局
- **默认尺寸**：300 × 240
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| items | 列表数据 | list-editor | 写前读实例 |  | 逐条添加列表项，填写文本、副标题、徽章、图标或头像即可，无需编写代码 |
| ↳ text | 文本 | text | 可直写 |  |  |
| ↳ subtext | 副标题 | text | 可直写 |  |  |
| ↳ badge | 徽章 | text | 可直写 |  |  |
| ↳ icon | 图标 | icon-picker | 照抄实例 |  |  |
| ↳ avatarUrl | 头像图片地址 | text | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| layout | 排列方向 | select | 可直写 |  |  |
| showDivider | 分隔线 | toggle | 可直写 |  |  |
| showIcon | 显示图标 | toggle | 可直写 |  |  |
| itemHeight | 项高度 | number | 可直写 |  |  |
| gap | 项间距 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| paddingY | 垂直内边距 | number | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| textFontSize | 文字字号 | number | 可直写 |  |  |
| textFontWeight | 文字字重 | select | 可直写 |  |  |
| subtextColor | 副标题颜色 | color | 可直写 |  |  |
| subtextFontSize | 副标题字号 | number | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| itemBgColor | 项背景色 | color | 可直写 |  |  |
| itemHoverColor | 悬停色 | color | 可直写 |  |  |
| dividerColor | 分隔线颜色 | color | 可直写 |  |  |
| badgeColor | 徽章文字色 | color | 可直写 |  |  |
| badgeBgColor | 徽章背景色 | color | 可直写 |  |  |
| iconSize | 图标大小 | number | 可直写 |  |  |
| avatarSize | 头像大小 | number | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"items":[{"text":"列表项一","subtext":"","icon":"star","avatarUrl":"","badge":""},{"text":"列表项二","subtext":"","icon":"info","avatarUrl":"","badge":""},{"text":"列表项三","subtext":"","icon":"check_circle","avatarUrl":"","badge":""}],"layout":"vertical","showDivider":true,"showIcon":true,"itemHeight":48,"textColor":"rgba(255,255,255,0.85)","textFontSize":14,"textFontWeight":"normal","subtextColor":"rgba(255,255,255,0.45)","subtextFontSize":12,"dividerColor":"rgba(255,255,255,0.08)","bgColor":"transparent","itemBgColor":"transparent","itemHoverColor":"rgba(255,255,255,0.04)","badgeColor":"#FF9800","badgeBgColor":"rgba(255,152,0,0.15)","borderEnabled":false,"borderColor":"rgba(255,255,255,0.1)","borderWidth":1,"borderRadius":6,"paddingX":0,"paddingY":0,"gap":0,"iconSize":20,"avatarSize":36}
```

#### 水平步骤条 `steps`

- **分类**：布局组件
- **说明**：水平流程步骤指示器，支持圆点/数字/方形样式、完成/进行/未开始状态
- **默认尺寸**：480 × 120
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| steps | 步骤数据 | list-editor | 写前读实例 |  | 逐条添加步骤，填写标题和描述即可；切换「接口读取」时由接口响应驱动 |
| ↳ title | 标题 | text | 可直写 |  |  |
| ↳ description | 描述 | text | 可直写 |  |  |
| current | 当前步骤 | number | 可直写 |  | 0 表示第一步正在进行，从 0 开始计数；接口返回数字或 current 字段时自动更新 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| variant | 样式 | select | 可直写 |  |  |
| showDescription | 显示描述 | toggle | 可直写 |  |  |
| showLastConnector | 末尾连接线 | toggle | 可直写 |  | 在最后一步之后继续绘制连接线，形成闭环 |
| stepSize | 步骤点大小 | number | 可直写 |  |  |
| gap | 步骤间距 | number | 可直写 |  | 相邻步骤之间的距离，垂直模式下同时保证连接线最小长度 |
| activeColor | 进行中颜色 | color | 可直写 |  |  |
| completedColor | 已完成颜色 | color | 可直写 |  |  |
| pendingColor | 未开始颜色 | color | 可直写 |  |  |
| activeBgColor | 进行中背景 | color | 可直写 |  |  |
| completedBgColor | 已完成背景 | color | 可直写 |  |  |
| connectorColor | 连接线颜色 | color | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| descColor | 描述颜色 | color | 可直写 |  |  |
| descFontSize | 描述字号 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"steps":[{"title":"步骤一","description":"填写信息"},{"title":"步骤二","description":"确认信息"},{"title":"步骤三","description":"完成提交"}],"current":1,"variant":"dot","showDescription":true,"showLastConnector":false,"gap":0,"activeColor":"#FF9800","completedColor":"#4CAF50","pendingColor":"rgba(255,255,255,0.25)","activeBgColor":"rgba(255,152,0,0.15)","completedBgColor":"rgba(76,175,80,0.15)","connectorColor":"rgba(255,255,255,0.15)","titleColor":"rgba(255,255,255,0.85)","titleFontSize":14,"descColor":"rgba(255,255,255,0.45)","descFontSize":12,"stepSize":28,"direction":"horizontal"}
```

#### 垂直步骤条 `steps-vertical`

- **分类**：布局组件
- **说明**：垂直流程步骤指示器，支持圆点/数字/方形样式、完成/进行/未开始状态
- **默认尺寸**：260 × 340
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| steps | 步骤数据 | list-editor | 写前读实例 |  | 逐条添加步骤，填写标题和描述即可；切换「接口读取」时由接口响应驱动 |
| ↳ title | 标题 | text | 可直写 |  |  |
| ↳ description | 描述 | text | 可直写 |  |  |
| current | 当前步骤 | number | 可直写 |  | 0 表示第一步正在进行，从 0 开始计数；接口返回数字或 current 字段时自动更新 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| variant | 样式 | select | 可直写 |  |  |
| showDescription | 显示描述 | toggle | 可直写 |  |  |
| showLastConnector | 末尾连接线 | toggle | 可直写 |  | 在最后一步之后继续绘制连接线，形成闭环 |
| stepSize | 步骤点大小 | number | 可直写 |  |  |
| gap | 步骤间距 | number | 可直写 |  | 相邻步骤之间的距离，垂直模式下同时保证连接线最小长度 |
| activeColor | 进行中颜色 | color | 可直写 |  |  |
| completedColor | 已完成颜色 | color | 可直写 |  |  |
| pendingColor | 未开始颜色 | color | 可直写 |  |  |
| activeBgColor | 进行中背景 | color | 可直写 |  |  |
| completedBgColor | 已完成背景 | color | 可直写 |  |  |
| connectorColor | 连接线颜色 | color | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| descColor | 描述颜色 | color | 可直写 |  |  |
| descFontSize | 描述字号 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"steps":[{"title":"步骤一","description":"填写信息"},{"title":"步骤二","description":"确认信息"},{"title":"步骤三","description":"完成提交"}],"current":1,"variant":"dot","showDescription":true,"showLastConnector":false,"gap":8,"activeColor":"#FF9800","completedColor":"#4CAF50","pendingColor":"rgba(255,255,255,0.25)","activeBgColor":"rgba(255,152,0,0.15)","completedBgColor":"rgba(76,175,80,0.15)","connectorColor":"rgba(255,255,255,0.15)","titleColor":"rgba(255,255,255,0.85)","titleFontSize":14,"descColor":"rgba(255,255,255,0.45)","descFontSize":12,"stepSize":28,"direction":"vertical"}
```

#### 时间线 `timeline`

- **分类**：布局组件
- **说明**：时间轴组件，支持左侧/右侧/交替三种布局模式，展示事件时间序列
- **默认尺寸**：400 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| items | 时间线数据 | list-editor | 写前读实例 |  | 逐条添加事件，填写标题/描述/时间/颜色即可；切换「接口读取」时由接口响应驱动 |
| ↳ title | 标题 | text | 可直写 |  |  |
| ↳ content | 描述 | text | 可直写 |  |  |
| ↳ timestamp | 时间 | text | 可直写 |  |  |
| ↳ color | 圆点颜色 | color | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| mode | 布局模式 | select | 可直写 |  |  |
| dotSize | 圆点大小 | number | 可直写 |  |  |
| itemGap | 项间距 | number | 可直写 |  |  |
| paddingX | 水平内边距 | number | 可直写 |  |  |
| dotColor | 圆点颜色 | color | 可直写 |  |  |
| lineColor | 连线颜色 | color | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| contentColor | 内容颜色 | color | 可直写 |  |  |
| timestampColor | 时间戳颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| contentFontSize | 内容字号 | number | 可直写 |  |  |
| timestampFontSize | 时间戳字号 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"items":[{"title":"事件一","content":"这是事件一的内容描述。","timestamp":"2024-01-01","color":""},{"title":"事件二","content":"这是事件二的内容描述。","timestamp":"2024-03-15","color":""},{"title":"事件三","content":"这是事件三的内容描述。","timestamp":"2024-06-30","color":""}],"mode":"left","dotSize":12,"lineColor":"rgba(255,255,255,0.15)","dotColor":"#FF9800","titleColor":"rgba(255,255,255,0.85)","titleFontSize":14,"contentColor":"rgba(255,255,255,0.6)","contentFontSize":13,"timestampColor":"rgba(255,255,255,0.35)","timestampFontSize":12,"itemGap":20,"paddingX":16}
```

#### 水平分割线 `divider`

- **分类**：布局组件
- **说明**：水平分割线，支持实线/虚线/点线/渐变，可带文字与数据源
- **默认尺寸**：360 × 48
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| variant | 样式 | select | 可直写 |  |  |
| color | 颜色 | color | 可直写 |  |  |
| gradientColor | 渐变主色 | color | 可直写 |  |  |
| thickness | 粗细 | number | 可直写 |  |  |
| widthMode | 宽度 | select | 可直写 |  |  |
| widthValue | 固定宽度(px) | number | 可直写 |  |  |
| align | 水平对齐 | select | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| gap | 文字与线间距 | number | 可直写 |  |  |
| text | 文字 | text | 可直写 |  |  |
| textAlign | 文字位置 | select | 可直写 |  |  |
| fontSize | 文字字号 | number | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| textBg | 文字背景 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"variant":"solid","color":"rgba(255,255,255,0.12)","gradientColor":"rgba(255,255,255,0.12)","thickness":1,"widthMode":"full","widthValue":320,"align":"center","paddingX":8,"paddingY":0,"gap":12,"text":"","textAlign":"center","fontSize":14,"textColor":"rgba(255,255,255,0.6)","textBg":"transparent"}
```

#### 垂直分割线 `divider-vertical`

- **分类**：布局组件
- **说明**：垂直分割线，支持实线/虚线/点线/渐变，默认居中于容器
- **默认尺寸**：20 × 160
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| variant | 样式 | select | 可直写 |  |  |
| color | 颜色 | color | 可直写 |  |  |
| gradientColor | 渐变主色 | color | 可直写 |  |  |
| thickness | 粗细 | number | 可直写 |  |  |
| heightMode | 长度 | select | 可直写 |  |  |
| heightValue | 固定长度(px) | number | 可直写 |  |  |
| align | 垂直对齐 | select | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"orientation":"vertical","variant":"solid","color":"rgba(255,255,255,0.12)","gradientColor":"rgba(255,255,255,0.12)","thickness":1,"heightMode":"full","heightValue":120,"align":"center","paddingX":8,"paddingY":0}
```

#### 警告提示 `alert`

- **分类**：布局组件
- **说明**：警告横幅，支持 success/info/warning/error 四种类型、可关闭
- **默认尺寸**：400 × 60
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| severity | 类型 | select | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| showDescription | 显示描述 | toggle | 可直写 |  |  |
| description | 描述 | textarea | 可直写 |  |  |
| showIcon | 显示图标 | toggle | 可直写 |  |  |
| iconMode | 图标来源 | select | 可直写 |  |  |
| icon | 自定义图标 | icon-picker | 照抄实例 |  |  |
| iconColor | 图标颜色 | color | 可直写 |  |  |
| closable | 可关闭 | toggle | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| titleField | 标题字段路径 | text | 可直写 |  |  |
| descriptionField | 描述字段路径 | text | 可直写 |  |  |
| variant | 风格 | select | 可直写 |  |  |
| customColors | 自定义颜色 | toggle | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| descriptionColor | 描述颜色 | color | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| iconSize | 图标大小 | number | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| fontSize | 描述字号 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"severity":"info","title":"提示标题","showTitle":true,"description":"这是一段描述文字","showDescription":true,"showIcon":true,"iconMode":"type","icon":"material:warning","iconColor":"","closable":false,"variant":"standard","customColors":false,"titleColor":"","descriptionColor":"","paddingX":14,"paddingY":10,"iconSize":22,"fontSize":14,"titleFontSize":15,"borderRadius":6,"titleField":"title","descriptionField":"description"}
```

#### 文字提示 `tooltip`

- **分类**：布局组件
- **说明**：悬浮/点击展示提示文字，支持四方向、箭头、主题色
- **默认尺寸**：120 × 30
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| triggerText | 触发文字 | text | 可直写 |  |  |
| triggerStyle | 触发形态 | select | 可直写 |  |  |
| triggerIcon | 触发图标 | icon-picker | 照抄实例 |  |  |
| text | 提示内容 | textarea | 可直写 |  |  |
| placement | 方向 | select | 可直写 |  |  |
| trigger | 触发方式 | select | 可直写 |  |  |
| showArrow | 显示箭头 | toggle | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| textField | 内容字段路径 | text | 可直写 |  |  |
| iconColor | 图标颜色 | color | 可直写 |  |  |
| triggerIconSize | 图标大小 | number | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字色 | color | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| padding | 内边距 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| maxWidth | 最大宽度 | number | 可直写 |  |  |
| triggerColor | 触发文字色 | color | 可直写 |  |  |
| triggerUnderline | 触发文字下划线 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"text":"这是一段提示文字","placement":"top","trigger":"hover","triggerStyle":"icon-text","triggerIcon":"material:info","triggerIconSize":16,"iconColor":"","showArrow":true,"bgColor":"rgba(50,50,50,0.9)","textColor":"#ffffff","fontSize":12,"padding":6,"borderRadius":4,"maxWidth":200,"triggerText":"悬停查看","triggerColor":"rgba(255,255,255,0.7)","triggerUnderline":true,"textField":"text"}
```

### 分类：ccat_form（17）

#### 表单容器 `form-container`

- **分类**：表单组件
- **说明**：表单容器
- **默认尺寸**：320 × 360
- **能力**：resizable/draggable/embeddable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| __formFields | 表单字段 | form-fields | 写前读实例 |  |  |
| submitMethod | 提交方式 | select | 可直写 |  |  |
| submitUrl | 提交地址 | text | 可直写 |  | 留空则提交功能不生效，仅展示结构 |
| authToken | 认证方式 | select | 可直写 |  |  |
| afterAction | 成功后动作 | select | 可直写 |  |  |
| redirectUrl | 跳转地址 | text | 可直写 |  |  |
| okMessage | 成功提示 | text | 可直写 |  |  |
| afterWriteVar | 写入变量名 | text | 可直写 |  | 提交成功后把响应写入该场景变量 |
| afterRefreshSourceIds | 刷新组件数据源 | text | 可直写 |  | 提交成功后重新拉取这些组件绑定的接口 |
| afterEventId | 触发的事件ID | text | 可直写 |  | 提交成功后派发该事件绑定 |
| errMessage | 失败提示 | text | 可直写 |  |  |
| loadingHint | 提交时加载态 | toggle | 可直写 |  | 提交期间按钮显示加载转圈并禁用，防止重复提交 |
| showHeader | 显示标题区 | toggle | 可直写 |  | 需同时填写标题或副标题后生效 |
| title | 标题 | text | 可直写 |  |  |
| subtitle | 副标题 | text | 可直写 |  |  |
| showSubmit | 显示提交按钮 | toggle | 可直写 |  |  |
| submitText | 按钮文字 | text | 可直写 |  |  |
| submitWidthMode | 按钮宽度 | select | 可直写 |  |  |
| submitWidth | 固定宽度 | number | 可直写 |  |  |
| submitAlign | 按钮对齐 | select | 可直写 |  |  |
| submitBgColor | 按钮背景色 | color | 可直写 |  |  |
| submitTextColor | 按钮文字色 | color | 可直写 |  |  |
| showReset | 显示重置按钮 | toggle | 可直写 |  |  |
| resetText | 重置文字 | text | 可直写 |  |  |
| resetVariant | 重置样式 | select | 可直写 |  |  |
| columns | 列数 | number | 可直写 |  | 空态占位示意图的列数；发布端子控件按画布位置自由排布，不受列数约束 |
| fieldGap | 控件间距 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| bgEnabled | 背景 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| borderEnabled | 边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"submitMethod":"POST","submitUrl":"","authToken":false,"afterAction":"none","afterWriteVar":"","afterRefreshSourceIds":[],"afterEventId":"","redirectUrl":"","okMessage":"提交成功","errMessage":"提交失败","loadingHint":true,"showHeader":false,"title":"","subtitle":"","columns":1,"showSubmit":true,"submitText":"提交","submitWidthMode":"full","submitWidth":180,"submitAlign":"center","submitBgColor":"#1976d2","submitTextColor":"#ffffff","showReset":false,"resetText":"重置","resetVariant":"outlined","bgEnabled":true,"bgColor":"rgba(255,255,255,0.04)","borderEnabled":true,"borderColor":"#4c5b70","borderRadius":6,"paddingX":16,"paddingY":12,"fieldGap":10}
```

#### 按钮 `form-button`

- **分类**：表单组件
- **说明**：表单按钮
- **默认尺寸**：120 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 按钮文字 | text | 可直写 |  |  |
| variant | 样式 | select | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  | 控制按钮高度与左右内距（宽度由文字与图标决定）；文字大小请用下方「字号」 |
| fullWidth | 宽度撑满 | toggle | 可直写 |  | 开：按钮铺满拖动框（宽高都随框拉伸），此时下方对齐/缩放设置不生效；关：按内容自然尺寸显示，在拖动框内居中并可等比缩放 |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 字重 | number | 可直写 |  |  |
| letterSpacing | 字间距 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| borderColor | 边框色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  |  |
| icon | 图标 | icon-picker | 照抄实例 |  |  |
| iconPosition | 图标位置 | select | 可直写 |  |  |
| iconGap | 图标间距 | number | 可直写 |  | 图标与文字之间的距离（像素） |
| iconOnly | 纯图标按钮 | toggle | 可直写 |  | 仅显示图标，隐藏按钮文字 |
| __action | 点击行为 | button-action | 非数据 |  | 配置按钮点击后触发的行为（跳转/打开链接/弹窗/调用接口等），映射为事件绑定 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 水平对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |

**默认配置（defaultConfig）**

```json
{"text":"提交","variant":"contained","size":"medium","bgColor":"#1976d2","textColor":"#ffffff","fontSize":14,"fontWeight":500,"letterSpacing":0,"borderRadius":4,"borderColor":"","borderWidth":1,"shadow":"none","icon":"","iconPosition":"left","iconGap":6,"iconOnly":false,"fullWidth":false,"disabled":false,"scaleFit":true,"align":"center","vAlign":"center"}
```

#### 输入框 `form-input`

- **分类**：表单组件
- **说明**：单行文本输入框
- **默认尺寸**：280 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  |  |
| placeholder | 占位文字 | text | 可直写 |  |  |
| value | 默认值 | text | 可直写 |  |  |
| inputType | 类型 | select | 可直写 |  |  |
| labelPlacement | 标签位置 | select | 可直写 |  | 内置悬浮：标题常驻边框左上角缺口（经典 Material 风格），占位提示信息常驻输入框内；外部上方：标签在输入框上方；无标签：仅显示占位文字 |
| required | 必填 | toggle | 可直写 |  |  |
| clearable | 一键清空 | toggle | 可直写 |  | 输入内容非空时显示清除按钮 |
| maxLength | 最大长度 | number | 可直写 |  | 允许输入的最大字符数，0 表示不限制 |
| showCount | 字数统计 | toggle | 可直写 |  | 在输入框下方显示已输入/限制字符数 |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| readonly | 只读 | toggle | 可直写 |  | 可聚焦、可复制，但不能编辑 |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| focusBorderColor | 聚焦边框色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  | 输入框内文字的粗细（标题标签字重由 MUI 控制，此处仅作用于输入内容） |
| labelColor | 标签颜色 | color | 可直写 |  | 悬浮/上方标签的文字颜色，留空跟随输入文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 内置悬浮与外部上方标签均生效；0 或留空表示跟随输入框字号 |
| labelBgColor | 标签背景色 | color | 可直写 |  | 内置悬浮标签的底色，留空跟随输入框背景色（形成无缝缺口）；可设为对比色做成徽章 |
| labelRadius | 标签背景圆角 | number | 可直写 |  | 标签背景胶囊的圆角(px)，0 为直角；控制背景形状 |
| labelGap | 标签间距 | number | 可直写 |  | 外部上方标签与输入框之间的间距（像素）；仅「外部上方」标签位置生效 |
| helperText | 帮助文字 | text | 可直写 |  | 输入框下方常驻说明文字，校验出错时让位于错误提示 |
| prefixText | 前缀文本 | text | 可直写 |  | 显示在输入框左侧的固定文字（如 ¥、+86） |
| suffixText | 后缀文本 | text | 可直写 |  | 显示在输入框右侧的固定文字（如 元、kg、%） |
| paddingX | 水平内边距 | number | 可直写 |  | 输入内容与左右边框的距离(px)，默认 14 |
| align | 文字对齐 | select | 可直写 |  | 输入文字的对齐方式 |
| autocomplete | 自动填充 | select | 可直写 |  | 提示浏览器自动填充（登录/地址场景） |

**默认配置（defaultConfig）**

```json
{"label":"姓名","placeholder":"请输入姓名","value":"","inputType":"text","labelPlacement":"inside","required":false,"clearable":false,"maxLength":0,"showCount":false,"disabled":false,"readonly":false,"errorColor":"#f44336","bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","borderWidth":1,"focusBorderColor":"#1976d2","borderRadius":4,"fontSize":14,"fontWeight":"normal","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4,"labelGap":4,"helperText":"","prefixText":"","suffixText":"","paddingX":14,"align":"left","autocomplete":""}
```

#### 文本域 `form-textarea`

- **分类**：表单组件
- **说明**：多行文本输入框
- **默认尺寸**：280 × 120
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| fieldName | 字段名 | text | 可直写 |  |  |
| label | 标签 | text | 可直写 |  |  |
| placeholder | 占位文字 | text | 可直写 |  |  |
| value | 默认值 | text | 可直写 |  |  |
| rows | 行数 | number | 可直写 |  |  |
| labelPlacement | 标签位置 | select | 可直写 |  | 内置悬浮：标题常驻边框左上角缺口（经典 Material 风格），占位提示信息常驻输入框内；外部上方：标签在输入框上方；无标签：仅显示占位文字 |
| required | 必填 | toggle | 可直写 |  |  |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| focusBorderColor | 聚焦边框色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  | 文本域内文字的粗细 |
| labelColor | 标签颜色 | color | 可直写 |  | 悬浮/上方标签的文字颜色，留空跟随输入文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 内置悬浮与外部上方标签均生效；0 或留空表示跟随文本域字号 |
| labelBgColor | 标签背景色 | color | 可直写 |  | 内置悬浮标签的底色，留空跟随文本域背景色（形成无缝缺口）；可设为对比色做成徽章 |
| labelRadius | 标签背景圆角 | number | 可直写 |  | 标签背景胶囊的圆角(px)，0 为直角；控制背景形状 |
| labelGap | 标签间距 | number | 可直写 |  | 外部上方标签与文本域之间的间距（像素）；仅「外部上方」标签位置生效 |
| helperText | 帮助文字 | text | 可直写 |  | 文本域下方常驻说明文字，校验出错时让位于错误提示 |

**默认配置（defaultConfig）**

```json
{"label":"留言","placeholder":"请输入留言内容","value":"","rows":4,"labelPlacement":"inside","required":false,"disabled":false,"errorColor":"#f44336","bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","focusBorderColor":"#1976d2","borderRadius":4,"fontSize":14,"fontWeight":"normal","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4,"labelGap":4,"helperText":""}
```

#### 下拉选择 `form-select`

- **分类**：表单组件
- **说明**：下拉选择框
- **默认尺寸**：280 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| fieldName | 字段名 | text | 可直写 |  |  |
| label | 标签 | text | 可直写 |  |  |
| items | 选项列表 | list-editor | 写前读实例 |  | 逐条添加选项：显示名、提交值、图标；切换「接口读取」时改由接口响应驱动 |
| ↳ label | 显示名 | text | 可直写 |  |  |
| ↳ value | 提交值 | text | 可直写 |  |  |
| ↳ icon | 图标 | icon-picker | 照抄实例 |  |  |
| placeholder | 占位/未选提示 | text | 可直写 |  | 留空则默认选中首项；填写后下拉初始为空（可表达未选择），必填校验能正确拦截 |
| selectedIndex | 默认选中索引 | number | 可直写 |  | 有占位提示时：0=未选，>0=跳过占位的第 N 项 |
| labelPlacement | 标签位置 | select | 可直写 |  | 内置悬浮：标题常驻边框左上角缺口（Material 风格）；外部上方：标签在框上方；无标签：仅显示占位/选中文字 |
| helperText | 帮助文字 | text | 可直写 |  | 字段下方常驻说明，校验出错时让位于错误提示 |
| clearable | 一键清空 | toggle | 可直写 |  | 已选择时显示清除按钮，清空后回到未选状态 |
| required | 必填 | toggle | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiValueField | 选项值字段 | text | 可直写 |  | 接口返回对象的取值字段作为提交值；留空依次回退 id → value |
| apiLabelField | 选项显示字段 | text | 可直写 |  | 接口返回对象的显示字段作为下拉文字；留空依次回退 name → label → text → 值 |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| focusBorderColor | 聚焦边框色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  | 下拉框内文字的粗细 |
| labelColor | 标签颜色 | color | 可直写 |  | 悬浮/上方标签的文字颜色，留空跟随输入文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 内置悬浮与外部上方标签均生效；0 或留空表示跟随下拉框字号 |
| labelBgColor | 标签背景色 | color | 可直写 |  | 内置悬浮标签的底色，留空跟随下拉框背景色（形成无缝缺口）；可设为对比色做成徽章 |
| labelRadius | 标签背景圆角 | number | 可直写 |  | 标签背景胶囊的圆角(px)，0 为直角；控制背景形状 |
| labelGap | 标签间距 | number | 可直写 |  | 外部上方标签与下拉框之间的间距（像素）；仅「外部上方」标签位置生效 |

**默认配置（defaultConfig）**

```json
{"label":"城市","items":[{"label":"北京","value":"北京"},{"label":"上海","value":"上海"},{"label":"广州","value":"广州"},{"label":"深圳","value":"深圳"}],"placeholder":"","selectedIndex":0,"labelPlacement":"inside","helperText":"","clearable":false,"required":false,"disabled":false,"bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","borderWidth":1,"focusBorderColor":"#1976d2","borderRadius":4,"fontSize":14,"fontWeight":"normal","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4,"labelGap":4}
```

#### 复选框 `form-checkbox`

- **分类**：表单组件
- **说明**：复选框
- **默认尺寸**：200 × 42
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签文字 | text | 可直写 |  |  |
| checked | 默认勾选 | toggle | 可直写 |  |  |
| indeterminate | 半选状态 | toggle | 可直写 |  | 显示为半选（横线）图标，常用于「全选」母项；优先于勾选状态 |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| helperText | 帮助文字 | text | 可直写 |  | 复选框下方常驻说明文字，校验出错时让位于错误提示 |
| required | 必填 | toggle | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 水平对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| accentColor | 选中颜色 | color | 可直写 |  |  |
| uncheckedColor | 未选中颜色 | color | 可直写 |  | 未勾选时方框的颜色，留空跟随选中颜色 |
| fontSize | 字号 | number | 可直写 |  |  |
| bgColor | 底色 | color | 可直写 |  | 留空为透明；底色挂在缩放内层，会随拖动框一起放大缩小 |
| borderColor | 边框色 | color | 可直写 |  | 留空无边框；配合下方圆角使用 |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 | 0 | 面板值 × 10 = 实际像素（与表单组其它控件同一口径）；需设置底色或边框后才可见 |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| opacity | 不透明度 | slider | 可直写 | 1 |  |
| fontWeight | 标签字重 | select | 可直写 | 400 |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"同意服务条款","checked":false,"indeterminate":false,"labelPlacement":"right","helperText":"","required":false,"validateMessage":"","errorColor":"#f44336","disabled":false,"size":"medium","textColor":"#333333","accentColor":"#1976d2","fontSize":14,"scaleFit":true,"align":"center","vAlign":"center"}
```

#### 单选组 `form-radio`

- **分类**：表单组件
- **说明**：单选按钮组
- **默认尺寸**：280 × 100
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 组标签 | text | 可直写 |  |  |
| items | 选项列表 | list-editor | 写前读实例 |  | 逐条添加选项：显示名、提交值、图标；切换「接口读取」时改由接口响应驱动 |
| ↳ label | 显示名 | text | 可直写 |  |  |
| ↳ value | 提交值 | text | 可直写 |  |  |
| ↳ icon | 图标 | icon-picker | 照抄实例 |  |  |
| selectedIndex | 默认选中索引 | number | 可直写 |  | 对应选项列表中的第 N 项（0 起）；超出范围则不预选；接口模式下恒取第 1 项 |
| direction | 排列方向 | select | 可直写 |  |  |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| helperText | 帮助文字 | text | 可直写 |  | 选项组下方常驻说明文字，校验出错时让位于错误提示 |
| required | 必填 | toggle | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiValueField | 选项值字段 | text | 可直写 |  | 接口返回对象的取值字段作为提交值；留空依次回退 id → value |
| apiLabelField | 选项显示字段 | text | 可直写 |  | 接口返回对象的显示字段作为选项文字；留空依次回退 name → label → text → 值 |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 水平对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| accentColor | 强调色 | color | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"性别","items":[{"label":"男","value":"男"},{"label":"女","value":"女"}],"selectedIndex":0,"direction":"vertical","labelPlacement":"top","size":"small","helperText":"","required":false,"validateMessage":"","errorColor":"#f44336","disabled":false,"textColor":"#333333","accentColor":"#1976d2","fontSize":14,"scaleFit":true,"align":"center","vAlign":"center"}
```

#### 标签 `form-label`

- **分类**：表单组件
- **说明**：表单标签文字
- **默认尺寸**：32 × 22
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 文字 | text | 可直写 |  | 接口模式下作为数据到达前的占位文案 |
| suffix | 后缀文字 | text | 可直写 |  | 排在必填星号之前；留空不显示 |
| required | 必填标记 | toggle | 可直写 |  | 在文字后追加星号 * |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiTextField | 文字取值字段 | text | 可直写 |  | 从接口响应中取该字段作为标签文字；留空依次回退 text → label → name → value → title |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 文字对齐 | select | 可直写 |  | 文字（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |
| textColor | 文字颜色 | color | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  |  |
| lineHeight | 行高 | number | 可直写 |  | 倍数；默认 1.4375（对齐 MUI FormLabel 约定与发布端） |
| letterSpacing | 字间距 | number | 可直写 |  | 单位 px；0 表示不调整间距 |
| textDecoration | 文字装饰 | select | 可直写 |  |  |
| errorColor | 必填星号色 | color | 可直写 |  | 仅开启必填标记时生效 |
| bgColor | 背景色 | color | 可直写 |  | 留空为透明 |
| paddingX | 左右内边距 | number | 可直写 |  | 有底色时给出左右留白；0 表示不额外留白 |
| paddingY | 上下内边距 | number | 可直写 |  | 有底色时给出上下留白；0 表示不额外留白 |
| borderRadius | 圆角 | number | 可直写 |  | 档位 ×10 px；4 约为胶囊形 |
| opacity | 不透明度 | number | 可直写 |  | 0 完全透明、1 完全不透明 |

**默认配置（defaultConfig）**

```json
{"text":"标签","suffix":"","required":false,"textColor":"#333333","fontSize":14,"fontWeight":"normal","textDecoration":"none","lineHeight":1.4375,"letterSpacing":0,"align":"center","vAlign":"center","scaleFit":true,"errorColor":"#f44336","bgColor":"","paddingX":0,"paddingY":0,"borderRadius":0,"opacity":1,"dataSourceId":"","dataMode":"static","apiUrl":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","authEnabled":false,"apiTextField":""}
```

#### 开关 `form-switch`

- **分类**：表单组件
- **说明**：开关
- **默认尺寸**：200 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key；开关提交布尔值 |
| label | 标签文字 | text | 可直写 |  |  |
| checked | 默认开启 | toggle | 可直写 |  |  |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| helperText | 帮助文字 | text | 可直写 |  | 开关下方常驻说明文字，校验出错时让位于错误提示 |
| required | 必填 | toggle | 可直写 |  | 开启后必须打开开关才能提交（提交时统一拦截并提示） |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 水平对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| accentColor | 开启颜色 | color | 可直写 |  | 开启时滑块与轨道的颜色 |
| trackOffColor | 关闭轨道色 | color | 可直写 |  |  |
| trackOffOpacity | 关闭轨道透明度 | slider | 可直写 |  |  |
| trackOnOpacity | 开启轨道透明度 | slider | 可直写 |  |  |
| thumbOffColor | 关闭滑块色 | color | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| bgColor | 底色 | color | 可直写 |  | 留空为透明；底色挂在缩放内层，会随拖动框一起放大缩小 |
| borderColor | 边框色 | color | 可直写 |  | 留空无边框；配合下方圆角使用 |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 | 0 | 面板值 × 10 = 实际像素（与表单组其它控件同一口径）；需设置底色或边框后才可见 |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| paddingY | 上下内边距 | number | 可直写 |  |  |
| opacity | 不透明度 | slider | 可直写 | 1 |  |
| fontWeight | 标签字重 | select | 可直写 | 400 |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"启用通知","checked":false,"labelPlacement":"right","size":"medium","helperText":"","required":false,"validateMessage":"","errorColor":"#f44336","disabled":false,"textColor":"#333333","accentColor":"#1976d2","fontSize":14,"scaleFit":true,"align":"center","vAlign":"center"}
```

#### 滑块 `form-slider`

- **分类**：表单组件
- **说明**：范围滑块
- **默认尺寸**：280 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  |  |
| min | 最小值 | number | 可直写 |  |  |
| max | 最大值 | number | 可直写 |  |  |
| step | 步长 | number | 可直写 |  |  |
| value | 默认值 | number | 可直写 |  |  |
| dataMode | 数据模式 | select | 可直写 |  | 静态值：手动填写；API 轮询：配置 HTTP 接口自动拉取当前值；数据源绑定：关联编辑器数据源 |
| apiUrl | API 地址 | text | 可直写 |  |  |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取，不轮询 |
| apiDataPath | 数据路径 | text | 可直写 |  | 从 JSON 响应中提取数值的路径，如 data.level 或 result.position |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后自动从认证组件读取 Token 并注入 Authorization header |
| dataSourceId | 数据源 | datasource | 勿凭空造 |  |  |
| field | 数据字段 | datafield | 勿凭空造 |  |  |
| showValue | 显示当前值 | toggle | 可直写 |  | 在标签行右侧实时回显当前数值 |
| valueSuffix | 数值单位 | text | 可直写 |  | 回显数值后的单位文字 |
| valueBubble | 数值气泡 | toggle | 可直写 |  | 在滑块上方显示跟随移动的数值气泡；与「显示当前值」互不冲突，可同时开启 |
| showMinMax | 端点数值 | toggle | 可直写 |  | 在轨道下方显示最小/最大值，便于用户判断区间 |
| showTicks | 刻度标记 | toggle | 可直写 |  | 在轨道上等距绘制刻度线，便于用户预估拖动位置 |
| tickCount | 刻度数量 | number | 可直写 |  | 含两端；建议取「区间能被整除」的份数 + 1 |
| tickSize | 刻度高度 | number | 可直写 |  | 单位 px；高于轨道高度才能露出来，默认 8 |
| tickColor | 刻度颜色 | color | 可直写 |  | 留空跟随滑块颜色 |
| showTickLabels | 刻度数值 | toggle | 可直写 |  | 在刻度下方标注对应数值（如 0/25/50/75/100），按 min/max 与刻度数量自动等分 |
| helperText | 帮助文字 | text | 可直写 |  | 滑块下方常驻说明文字 |
| size | 尺寸 | select | 可直写 |  | 同时缩放轨道高度与滑块直径 |
| textColor | 文字颜色 | color | 可直写 |  |  |
| accentColor | 滑块颜色 | color | 可直写 |  | 轨道、填充条、滑块与数值回显共用同一强调色 |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  | 作用于标签文字（数值回显恒为中等字重） |
| labelColor | 标签文字色 | color | 可直写 |  | 留空跟随文字颜色；同时决定帮助文字的颜色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 0 表示跟随上方字号 |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| disabled | 禁用 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"音量","min":0,"max":100,"step":1,"value":50,"size":"medium","showValue":true,"valueSuffix":"","showMinMax":false,"valueBubble":false,"showTicks":false,"showTickLabels":false,"tickCount":5,"tickSize":8,"tickColor":"","helperText":"","disabled":false,"textColor":"#333333","accentColor":"#1976d2","labelColor":"","labelFontSize":0,"fontSize":14,"fontWeight":"normal","dataMode":"static","dataSourceId":"","field":"","apiUrl":"","apiPath":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","apiHeaders":"","apiBody":"","authEnabled":false}
```

#### 日期 `form-date`

- **分类**：表单组件
- **说明**：日期选择器
- **默认尺寸**：280 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  |  |
| value | 默认值 | text | 可直写 |  |  |
| defaultToToday | 默认今天 | toggle | 可直写 |  | 开启且未填「默认值」时，发布端用当天日期初始化（编辑区画布同步显示）；接口/数据源接管后自动隐藏（改由数据驱动，不再预填今天） |
| placeholder | 占位文字 | text | 可直写 |  | 原生日期框不支持占位提示，此处由覆盖层复刻：空值显示、有值时自动隐藏 |
| labelPlacement | 标签位置 | select | 可直写 |  | 内置悬浮：标题常驻边框左上角缺口；外部上方：标签在框上方；无标签：仅显示占位/日期 |
| required | 必填 | toggle | 可直写 |  |  |
| clearable | 一键清空 | toggle | 可直写 |  | 已选日期时显示清除按钮 |
| minDate | 最早日期 | text | 可直写 |  | 留空不限制 |
| maxDate | 最晚日期 | text | 可直写 |  | 留空不限制 |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| helperText | 帮助文字 | text | 可直写 |  | 日期框下方常驻说明文字，校验出错时让位 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| focusBorderColor | 聚焦边框色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  | 留空跟随控件文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 0 或留空表示跟随控件字号 |
| labelBgColor | 标签背景色 | color | 可直写 |  | 内置悬浮标签底色；留空跟随控件背景色形成无缝缺口 |
| labelRadius | 标签背景圆角 | number | 可直写 |  |  |
| labelGap | 标签间距 | number | 可直写 |  | 外部上方标签与控件之间的间距；仅「外部上方」标签位置生效 |
| dataMode | 数据模式 | select | 可直写 |  | 静态值：手动填写；API 轮询：配置 HTTP 接口自动拉取当前值；数据源绑定：关联编辑器数据源 |
| apiUrl | API 地址 | text | 可直写 |  |  |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取，不轮询 |
| apiDataPath | 数据路径 | text | 可直写 |  | 从 JSON 响应中提取日期字符串的路径，如 data.date 或 result.time |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后自动从认证组件读取 Token 并注入 Authorization header |
| dataSourceId | 数据源 | datasource | 勿凭空造 |  |  |
| field | 数据字段 | datafield | 勿凭空造 |  |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"选择日期","value":"","defaultToToday":false,"placeholder":"","labelPlacement":"inside","required":false,"clearable":false,"minDate":"","maxDate":"","dataMode":"static","dataSourceId":"","staticData":"","apiUrl":"","apiPath":"","apiMethod":"GET","apiHeaders":"","apiBody":"","apiInterval":0,"apiDataPath":"","authEnabled":null,"field":"","helperText":"","disabled":false,"bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","borderWidth":1,"focusBorderColor":"#1976d2","borderRadius":4,"fontSize":14,"fontWeight":"normal","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4,"labelGap":4}
```

#### 时间 `form-time`

- **分类**：表单组件
- **说明**：时间选择器
- **默认尺寸**：280 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  |  |
| value | 默认值 | text | 可直写 |  |  |
| placeholder | 占位文字 | text | 可直写 |  | 原生时间框不支持占位提示，此处由覆盖层复刻：空值显示、有值时自动隐藏 |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| stepMinutes | 分钟步长 | number | 可直写 |  | 相邻可选时间的分钟间隔（如 15 → 00/15/30/45） |
| required | 必填 | toggle | 可直写 |  |  |
| clearable | 一键清空 | toggle | 可直写 |  | 已选时间时显示清除按钮 |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| helperText | 帮助文字 | text | 可直写 |  | 时间框下方常驻说明文字，校验出错时让位 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| focusBorderColor | 聚焦边框色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  | 留空跟随控件文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 0 或留空表示跟随控件字号 |
| labelBgColor | 标签背景色 | color | 可直写 |  | 内置悬浮标签底色；留空跟随控件背景色形成无缝缺口 |
| labelRadius | 标签背景圆角 | number | 可直写 |  |  |
| labelGap | 标签间距 | number | 可直写 |  | 外部上方标签与控件之间的间距；仅「外部上方」标签位置生效 |
| dataMode | 数据模式 | select | 可直写 |  | 静态值：手动填写；API 轮询：配置 HTTP 接口自动拉取当前值；数据源绑定：关联编辑器数据源 |
| apiUrl | API 地址 | text | 可直写 |  |  |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取，不轮询 |
| apiDataPath | 数据路径 | text | 可直写 |  | 从 JSON 响应中提取时间字符串的路径，如 data.time 或 result.start |
| authEnabled | 认证注入 | select | 可直写 | null | 开启后自动从认证组件读取 Token 并注入 Authorization header |
| dataSourceId | 数据源 | datasource | 勿凭空造 |  |  |
| field | 数据字段 | datafield | 勿凭空造 |  |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"选择时间","value":"","placeholder":"","labelPlacement":"inside","stepMinutes":1,"required":false,"clearable":false,"dataMode":"static","dataSourceId":"","staticData":"","apiUrl":"","apiPath":"","apiMethod":"GET","apiHeaders":"","apiBody":"","apiInterval":0,"apiDataPath":"","authEnabled":null,"field":"","helperText":"","disabled":false,"bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","borderWidth":1,"focusBorderColor":"#1976d2","borderRadius":4,"fontSize":14,"fontWeight":"normal","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4,"labelGap":4}
```

#### 文件上传 `form-file`

- **分类**：表单组件
- **说明**：文件上传
- **默认尺寸**：280 × 96
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key（值为文件名） |
| label | 标签 | text | 可直写 |  |  |
| placeholder | 提示文字 | text | 可直写 |  | 拖放区中央的引导文案 |
| accept | 允许类型 | text | 可直写 |  | 原生 accept 语法；留空不限制；拖放投放同样按此过滤 |
| multiple | 允许多选 | toggle | 可直写 |  |  |
| maxFileSize | 单个大小上限(MB) | number | 可直写 |  | 超限文件被拒绝并提示；0 或留空表示不限制 |
| maxCount | 数量上限 | number | 可直写 |  | 多选时的最大文件数，超出的被拒绝并提示；0 或留空不限制 |
| labelPlacement | 标签位置 | select | 可直写 |  | 标签骑在虚线框上沿（拖放区占满整盒，内容居中）；旧档的「外部上方」自动按悬浮框沿渲染 |
| required | 必填 | toggle | 可直写 |  | 未选择文件时提交被拦截 |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| helperText | 帮助文字 | text | 可直写 |  | 拖放区下方常驻说明文字，校验出错时让位 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 虚线颜色 | color | 可直写 |  |  |
| focusBorderColor | 悬浮/拖入色 | color | 可直写 |  | 鼠标悬浮或文件拖入时的边框高亮色 |
| borderRadius | 圆角 | number | 可直写 |  | 拖放区圆角按像素生效（建议 0–24，超出按 24 处理） |
| fontSize | 字号 | number | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  | 留空跟随控件文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 0 或留空表示跟随控件字号 |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"上传文件","placeholder":"点击或拖拽文件到此处","accept":"","multiple":false,"maxFileSize":0,"maxCount":0,"labelPlacement":"inside","required":false,"helperText":"","disabled":false,"bgColor":"#f5f5f5","textColor":"#333333","borderColor":"#d0d0d8","borderWidth":1,"focusBorderColor":"#1976d2","borderRadius":8,"fontSize":14,"fontWeight":"normal","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4}
```

#### 数字步进 `form-number`

- **分类**：表单组件
- **说明**：数字步进
- **默认尺寸**：200 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  |  |
| value | 默认值 | number | 可直写 |  |  |
| min | 最小值 | number | 可直写 |  |  |
| max | 最大值 | number | 可直写 |  |  |
| step | 步长 | number | 可直写 |  |  |
| precision | 小数位 | number | 可直写 |  | 0 = 整数（步进结果按整数显示）；>0 按位四舍五入 |
| buttonPlacement | 按钮布局 | select | 可直写 |  |  |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| required | 必填 | toggle | 可直写 |  |  |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| helperText | 帮助文字 | text | 可直写 |  | 控件下方常驻说明文字，校验出错时让位 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| focusBorderColor | 聚焦边框色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  |  |
| accentColor | 按钮色 | color | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  | 留空跟随控件文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 0 或留空表示跟随控件字号 |
| labelBgColor | 标签背景色 | color | 可直写 |  | 内置悬浮标签底色；留空跟随控件背景色形成无缝缺口 |
| labelRadius | 标签背景圆角 | number | 可直写 |  |  |
| labelGap | 标签间距 | number | 可直写 |  | 仅「外部上方」标签位置生效 |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"数量","value":1,"min":0,"max":999,"step":1,"precision":0,"buttonPlacement":"both","labelPlacement":"inside","required":false,"helperText":"","disabled":false,"bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","borderWidth":1,"focusBorderColor":"#1976d2","borderRadius":2,"fontSize":14,"fontWeight":"normal","accentColor":"#1976d2","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4,"labelGap":4}
```

#### 分段控制器 `form-segmented`

- **分类**：表单组件
- **说明**：分段控制器
- **默认尺寸**：320 × 44
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  | 仅当「标签位置」不为「无」时显示；也用于推导表单字段名 |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| items | 选项列表 | list-editor | 写前读实例 |  | 逐条添加选项：显示名、提交值、图标；切换「接口读取」时改由接口响应驱动 |
| ↳ label | 显示名 | text | 可直写 |  |  |
| ↳ value | 提交值 | text | 可直写 |  |  |
| ↳ icon | 图标 | icon-picker | 照抄实例 |  |  |
| value | 默认选中值 | select | 可直写 |  | 选项来自上方「选项列表」；接口读取时恒取第 1 项 |
| required | 必填 | toggle | 可直写 |  |  |
| helperText | 帮助文字 | text | 可直写 |  | 控件下方常驻说明文字，校验出错时让位 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiValueField | 选项值字段 | text | 可直写 |  | 接口返回对象的取值字段作为提交值；留空依次回退 id → value |
| apiLabelField | 选项显示字段 | text | 可直写 |  | 接口返回对象的显示字段作为选项文字；留空依次回退 name → label → text → 值 |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| showIcon | 显示图标 | toggle | 可直写 |  | 仅对静态选项生效：接口读取的选项运行期不解析图标 |
| iconSize | 图标大小 | number | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| fullWidth | 宽度撑满 | toggle | 可直写 |  | 各段等分撑满整个组件宽度；全宽态不再叠加等比缩放 |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 水平对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |
| bgColor | 背景色 | color | 可直写 |  |  |
| activeBgColor | 选中背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| activeTextColor | 选中文字色 | color | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 字重 | select | 可直写 |  |  |
| activeFontWeight | 选中字重 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| gap | 间距 | number | 可直写 |  |  |
| disabled | 禁用 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"","labelPlacement":"none","items":[{"label":"选项一","value":"opt1","icon":""},{"label":"选项二","value":"opt2","icon":""},{"label":"选项三","value":"opt3","icon":""}],"value":"opt1","size":"medium","fullWidth":false,"block":false,"align":"center","vAlign":"center","scaleFit":true,"required":false,"helperText":"","showIcon":false,"iconSize":16,"bgColor":"rgba(255,255,255,0.06)","activeBgColor":"#FF9800","textColor":"rgba(255,255,255,0.6)","activeTextColor":"#ffffff","fontSize":13,"fontWeight":"normal","activeFontWeight":"600","borderRadius":8,"gap":4,"disabled":false}
```

#### 评分 `form-rate`

- **分类**：表单组件
- **说明**：评分
- **默认尺寸**：220 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  | 仅当「标签位置」不为「无」时显示；也用于推导表单字段名与无障碍名称 |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| value | 默认分值 | number | 可直写 |  | 0 = 未评分（必填校验视为未填）；超过「最大星数」时按最大星数计 |
| max | 最大星数 | number | 可直写 |  |  |
| allowHalf | 允许半星 | toggle | 可直写 |  | 开启后：鼠标点星的左半格取半星，方向键按 0.5 步进 |
| icon | 图标 | select | 可直写 |  |  |
| showText | 显示文字 | toggle | 可直写 |  | 开启后在星条右侧显示分值文案（如「满意」）；关闭时下方「文字字号/文字颜色」不生效 |
| required | 必填 | toggle | 可直写 |  | 「必填」语义为必须给出评分（0 分视为未评分） |
| helperText | 帮助文字 | text | 可直写 |  | 控件下方常驻说明文字，校验出错时让位 |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| color | 激活颜色 | color | 可直写 |  |  |
| inactiveColor | 未激活颜色 | color | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| customSize | 自定义大小 | number | 可直写 |  | 0 表示按尺寸档位 |
| gap | 间距 | number | 可直写 |  |  |
| fontSize | 文字字号 | number | 可直写 |  | 分值文案的字号；开启「显示文字」后生效 |
| textColor | 文字颜色 | color | 可直写 |  | 分值文案的颜色；开启「显示文字」后生效 |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：内容按设计基准等比放大/缩小并居中（保持比例、不拉伸变形），拖动框连续改变尺寸时实时跟随；关：始终按原始尺寸显示 |
| align | 水平对齐 | select | 可直写 |  | 星条（自然尺寸）在拖动框内的水平位置 |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容（自然尺寸）在拖动框内的垂直位置；默认居中 |
| bgColor | 背景色 | color | 可直写 |  | 留空为透明 |
| paddingX | 左右内边距 | number | 可直写 |  | 有底色时给出左右留白；0 表示不额外留白 |
| paddingY | 上下内边距 | number | 可直写 |  | 有底色时给出上下留白；0 表示不额外留白 |
| borderRadius | 圆角 | number | 可直写 |  | 档位 ×10 px；4 约为胶囊形 |
| opacity | 不透明度 | number | 可直写 |  | 0 完全透明、1 完全不透明；只读态在此基础上再压暗一半 |
| disabled | 只读 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"","labelPlacement":"none","value":3,"max":5,"allowHalf":false,"required":false,"helperText":"","icon":"star","color":"#FF9800","inactiveColor":"rgba(148,163,184,0.45)","size":"medium","customSize":0,"gap":4,"scaleFit":true,"align":"center","vAlign":"center","showText":false,"fontSize":13,"textColor":"#94A3B8","bgColor":"","paddingX":0,"paddingY":0,"borderRadius":0,"opacity":1,"disabled":false}
```

#### 级联选择 `form-cascader`

- **分类**：表单组件
- **说明**：级联选择器
- **默认尺寸**：280 × 56
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fieldName | 字段名 | text | 可直写 |  | 提交到接口时的字段 key |
| label | 标签 | text | 可直写 |  |  |
| placeholder | 占位/未选提示 | text | 可直写 |  |  |
| labelPlacement | 标签位置 | select | 可直写 |  |  |
| options | 选项数据 | cascader-options | 写前读实例 |  | 逐条编辑显示名与提交值，「添加下级选项」构成层级；旧的 JSON/逐行文本会自动解析进面板 |
| value | 默认选中路径 | select | 可直写 |  | 各级提交值用 / 分隔（也接受 JSON 数组）；留空则不预选任何项 |
| showPath | 显示完整路径 | toggle | 可直写 |  | 关闭则只显示末级名称 |
| separator | 路径分隔符 | text | 可直写 |  | 既用于触发器上的路径显示，也用于「提交值」选完整路径时的拼接（如 / 、- 、>） |
| submitMode | 提交值 | select | 可直写 |  | 表单提交时写入的取值口径：末级值 / 各级提交值以分隔符相连 / 各级显示名以分隔符相连 |
| clearable | 一键清空 | toggle | 可直写 |  |  |
| required | 必填 | toggle | 可直写 |  |  |
| helperText | 帮助文字 | text | 可直写 |  | 控件下方常驻说明文字，校验出错时让位 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiValueField | 取值字段 | text | 可直写 |  | 接口返回对象的取值字段；留空依次回退 value → id |
| apiLabelField | 显示字段 | text | 可直写 |  | 接口返回对象的显示字段；留空依次回退 label → name → text |
| apiChildrenField | 子级字段 | text | 可直写 |  | 接口返回对象的下级数组字段；留空依次回退 children → items |
| validateType | 额外校验 | select | 可直写 |  | 在必填之外附加格式校验，提交时统一拦截并提示 |
| validateMin | 数值下限 | number | 可直写 |  | 数字类型的取值下限（含等值）；留空不限制 |
| validateMax | 数值上限 | number | 可直写 |  | 数字类型的取值上限（含等值）；留空不限制 |
| validateRegex | 正则表达式 | text | 可直写 |  |  |
| validateMessage | 错误提示 | text | 可直写 |  | 优先级高于规则默认文案 |
| errorColor | 错误颜色 | color | 可直写 |  | 校验失败时边框与提示文字的颜色，默认红色 |
| disabled | 禁用 | toggle | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| focusBorderColor | 聚焦边框色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| accentColor | 选项强调色 | color | 可直写 |  | 展开面板中选中/悬浮项的背景色 |
| fontSize | 字号 | number | 可直写 |  |  |
| fontWeight | 文字字重 | select | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  | 留空跟随控件文字色 |
| labelFontSize | 标签字号 | number | 可直写 |  | 0 或留空表示跟随控件字号 |
| labelBgColor | 标签背景色 | color | 可直写 |  | 内置悬浮标签底色；留空跟随控件背景色形成无缝缺口 |
| labelRadius | 标签背景圆角 | number | 可直写 |  |  |
| labelGap | 标签间距 | number | 可直写 |  | 仅「外部上方」标签位置生效 |
| scaleFit | 文字随框缩放 | toggle | 可直写 |  | 开：字号随拖动框相对默认尺寸的倍率等比缩放（框放大一倍、文字也放大一倍，适配大屏）；关：字号固定 |

**默认配置（defaultConfig）**

```json
{"fieldName":"","label":"所在地区","options":"","value":[],"placeholder":"请选择地区","labelPlacement":"inside","showPath":true,"separator":" / ","submitMode":"leaf","clearable":false,"required":false,"helperText":"","disabled":false,"bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","borderWidth":1,"focusBorderColor":"#1976d2","borderRadius":4,"accentColor":"#1976d2","fontSize":14,"fontWeight":"normal","labelColor":"","labelFontSize":0,"labelBgColor":"","labelRadius":4,"labelGap":4}
```

### 分类：ccat_decoration（45）

#### 矩形 `decoration-rect`

- **分类**：装饰组件
- **说明**：矩形装饰组件
- **默认尺寸**：200 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"rgba(33, 150, 243, 0.3)","stroke":"#2196F3","strokeWidth":2,"borderRadius":0,"borderStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 圆形 `decoration-circle`

- **分类**：装饰组件
- **说明**：圆形装饰组件
- **默认尺寸**：150 × 150
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"rgba(33, 150, 243, 0.3)","stroke":"#2196F3","strokeWidth":2,"borderStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 线条 `decoration-line`

- **分类**：装饰组件
- **说明**：线条装饰组件
- **默认尺寸**：200 × 20
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 颜色 | color | 可直写 |  |  |
| strokeWidth | 粗细 | number | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| lineStyle | 线型 | select | 可直写 |  |  |
| direction | 方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineCap | 端点样式 | select | 可直写 |  | 线条两端的收口方式；虚线/点线下最明显（平头=短横、圆头=圆点） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineCap":"round","shadow":"none","stroke":"#2196F3","strokeWidth":3,"lineStyle":"solid","direction":"horizontal","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 箭头 `decoration-arrow`

- **分类**：装饰组件
- **说明**：箭头装饰组件
- **默认尺寸**：300 × 60
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| strokeWidth | 粗细 | number | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| lineStyle | 线条样式 | select | 可直写 |  |  |
| direction | 方向 | select | 可直写 |  |  |
| arrowShape | 箭头形状 | select | 可直写 |  |  |
| arrowType | 箭头类型 | select | 可直写 |  |  |
| arrowSize | 箭头大小 | number | 可直写 |  |  |
| arrowCount | 箭头数量 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineCap | 端点样式 | select | 可直写 |  | 线条两端的收口方式；虚线/点线下最明显（平头=短横、圆头=圆点） |
| lineJoin | 转折样式 | select | 可直写 |  | 多边形/星形等拐角处的连接方式 |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineCap":"round","lineJoin":"round","shadow":"none","color1":"#FF7BAC","color2":"#FF99C3","strokeWidth":1,"direction":"right","arrowType":"double","arrowSize":10,"arrowShape":"diamond","arrowCount":3,"lineStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 椭圆 `decoration-ellipse`

- **分类**：装饰组件
- **说明**：椭圆装饰组件
- **默认尺寸**：200 × 120
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"rgba(33, 150, 243, 0.3)","stroke":"#2196F3","strokeWidth":2,"borderStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 三角形 `decoration-triangle`

- **分类**：装饰组件
- **说明**：三角形装饰组件
- **默认尺寸**：150 × 130
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| direction | 方向 | select | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineJoin | 转折样式 | select | 可直写 |  | 多边形/星形等拐角处的连接方式 |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineJoin":"round","shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"rgba(33, 150, 243, 0.3)","stroke":"#2196F3","strokeWidth":2,"direction":"up","borderStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 多边形 `decoration-polygon`

- **分类**：装饰组件
- **说明**：多边形装饰组件
- **默认尺寸**：150 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| sides | 边数 | number | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineJoin | 转折样式 | select | 可直写 |  | 多边形/星形等拐角处的连接方式 |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineJoin":"round","shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"rgba(33, 150, 243, 0.3)","stroke":"#2196F3","strokeWidth":2,"sides":6,"borderStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 星形 `decoration-star`

- **分类**：装饰组件
- **说明**：星形装饰组件
- **默认尺寸**：150 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| points | 角数 | number | 可直写 |  |  |
| innerRatio | 内径比 | slider | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineJoin | 转折样式 | select | 可直写 |  | 多边形/星形等拐角处的连接方式 |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineJoin":"round","shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"rgba(255, 193, 7, 0.4)","stroke":"#FFC107","strokeWidth":2,"points":5,"innerRatio":0.4,"borderStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 圆环 `decoration-ring`

- **分类**：装饰组件
- **说明**：圆环装饰组件
- **默认尺寸**：120 × 120
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 颜色 | color | 可直写 |  |  |
| ringWidth | 环宽 | number | 可直写 |  |  |
| strokeWidth | 外环粗细 | number | 可直写 |  | 大于 0 时在环外侧再描一圈半透明细边（双环效果） |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| borderStyle | 线型 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","stroke":"#2196F3","ringWidth":6,"strokeWidth":0,"borderStyle":"solid","fill":"none","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 菱形 `decoration-diamond`

- **分类**：装饰组件
- **说明**：菱形装饰组件
- **默认尺寸**：150 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineJoin | 转折样式 | select | 可直写 |  | 多边形/星形等拐角处的连接方式 |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineJoin":"round","shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"rgba(33, 150, 243, 0.3)","stroke":"#2196F3","strokeWidth":2,"borderStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 十字 `decoration-cross`

- **分类**：装饰组件
- **说明**：十字/加号装饰组件
- **默认尺寸**：100 × 100
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 填充色 | color | 可直写 |  |  |
| thickness | 粗细 | number | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| gradientEnabled | 渐变填充 | toggle | 可直写 |  | 开：用渐变替代纯色填充（起始色→终止色）；关：使用「填充色」 |
| gradientFrom | 渐变起始色 | color | 可直写 |  |  |
| gradientTo | 渐变终止色 | color | 可直写 |  |  |
| gradientDirection | 渐变方向 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineJoin | 转折样式 | select | 可直写 |  | 多边形/星形等拐角处的连接方式 |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineJoin":"round","shadow":"none","gradientEnabled":false,"gradientFrom":"#2196F3","gradientTo":"#FF9800","gradientDirection":"to-right","fill":"#2196F3","stroke":"transparent","strokeWidth":0,"thickness":10,"opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 分隔线 `decoration-divider`

- **分类**：装饰组件
- **说明**：装饰性分隔线
- **默认尺寸**：200 × 20
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 颜色 | color | 可直写 |  |  |
| strokeWidth | 粗细 | number | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| lineStyle | 线条样式 | select | 可直写 |  |  |
| style | 样式 | select | 可直写 |  |  |
| gap | 双线间距 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineCap | 端点样式 | select | 可直写 |  | 线条两端的收口方式；虚线/点线下最明显（平头=短横、圆头=圆点） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineCap":"round","shadow":"none","stroke":"#2196F3","strokeWidth":2,"style":"single","gap":3,"lineStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 波浪线 `decoration-wave`

- **分类**：装饰组件
- **说明**：装饰性波浪线
- **默认尺寸**：200 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 颜色 | color | 可直写 |  |  |
| strokeWidth | 粗细 | number | 可直写 |  |  |
| lineStyle | 线条样式 | select | 可直写 |  |  |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| amplitude | 振幅 | number | 可直写 |  |  |
| wavelength | 波长 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineCap | 端点样式 | select | 可直写 |  | 线条两端的收口方式；虚线/点线下最明显（平头=短横、圆头=圆点） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineCap":"round","shadow":"none","stroke":"#2196F3","strokeWidth":2,"amplitude":10,"wavelength":30,"lineStyle":"solid","fill":"none","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 虚线框 `decoration-dashed-box`

- **分类**：装饰组件
- **说明**：虚线边框区域
- **默认尺寸**：200 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| dashLength | 线段长度 | number | 可直写 |  |  |
| gapLength | 间距 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineCap | 端点样式 | select | 可直写 |  | 线条两端的收口方式；虚线/点线下最明显（平头=短横、圆头=圆点） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineCap":"butt","shadow":"none","stroke":"#2196F3","strokeWidth":2,"dashLength":8,"gapLength":4,"borderRadius":0,"fill":"none","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 渐变块 `decoration-gradient`

- **分类**：装饰组件
- **说明**：渐变色块装饰
- **默认尺寸**：200 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| gradientFrom | 起始色 | color | 可直写 |  |  |
| gradientTo | 终止色 | color | 可直写 |  |  |
| direction | 方向 | select | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| animated | 渐变动画 | toggle | 可直写 |  |  |
| speed | 动画速度 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","gradientFrom":"#2196F3","gradientTo":"#FF9800","direction":"to-right","borderRadius":0,"stroke":"none","strokeWidth":0,"animated":false,"speed":3000,"opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 角标 `decoration-corner`

- **分类**：装饰组件
- **说明**：四角装饰标记
- **默认尺寸**：200 × 150
- **能力**：resizable/rotatable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 颜色 | color | 可直写 |  |  |
| strokeWidth | 粗细 | number | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| style | 样式 | select | 可直写 |  |  |
| size | 角标长度 | number | 可直写 |  |  |
| position | 位置 | select | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| lineCap | 端点样式 | select | 可直写 |  | 线条两端的收口方式；虚线/点线下最明显（平头=短横、圆头=圆点） |
| lineJoin | 转折样式 | select | 可直写 |  | 多边形/星形等拐角处的连接方式 |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"lineCap":"round","lineJoin":"round","shadow":"none","stroke":"#2196F3","size":15,"strokeWidth":2,"position":"all","style":"bracket","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 标记点 `decoration-dot`

- **分类**：装饰组件
- **说明**：装饰性标记点，支持多种形状
- **默认尺寸**：30 × 30
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| shape | 形状 | select | 可直写 |  |  |
| fill | 填充色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| stroke | 边框色 | color | 可直写 |  |  |
| strokeWidth | 边框宽度 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","fill":"#2196F3","stroke":"transparent","strokeWidth":0,"shape":"circle","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 网格背景 `decoration-grid`

- **分类**：装饰组件
- **说明**：网格图案背景
- **默认尺寸**：200 × 200
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 网格色 | color | 可直写 |  |  |
| strokeWidth | 线宽 | number | 可直写 |  |  |
| lineStyle | 线条样式 | select | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| spacing | 间距 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","stroke":"rgba(255,255,255,0.1)","strokeWidth":1,"spacing":20,"lineStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 斜线背景 `decoration-diagonal`

- **分类**：装饰组件
- **说明**：斜线填充图案
- **默认尺寸**：200 × 200
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| stroke | 线条色 | color | 可直写 |  |  |
| strokeWidth | 线宽 | number | 可直写 |  |  |
| lineStyle | 线条样式 | select | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| spacing | 间距 | number | 可直写 |  |  |
| angle | 角度 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","stroke":"rgba(255,255,255,0.1)","strokeWidth":1,"spacing":10,"angle":45,"lineStyle":"solid","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 点阵背景 `decoration-dots-pattern`

- **分类**：装饰组件
- **说明**：点阵填充图案
- **默认尺寸**：200 × 200
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fill | 点色 | color | 可直写 |  |  |
| shape | 形状 | select | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| dotSize | 点大小 | number | 可直写 |  |  |
| spacing | 间距 | number | 可直写 |  |  |
| shadow | 阴影 | select | 可直写 |  | 按形状轮廓投射（drop-shadow，镂空形状不会变成方块阴影） |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"shadow":"none","fill":"rgba(255,255,255,0.15)","dotSize":2,"spacing":12,"shape":"circle","opacity":1,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 科技感角标边框 `datav-border-1`

- **分类**：装饰组件
- **说明**：科技感角标边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":1,"color1":"#4fd2dd","color2":"#235fa7","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 线段角标边框 `datav-border-2`

- **分类**：装饰组件
- **说明**：线段角标边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":2,"color1":"#fff","color2":"rgba(255,255,255,0.6)","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 渐变线段边框 `datav-border-3`

- **分类**：装饰组件
- **说明**：渐变线段边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":3,"color1":"#2862b7","color2":"#2862b7","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 流星边框 `datav-border-4`

- **分类**：装饰组件
- **说明**：流星边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| reverse | 反转方向 | toggle | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":4,"color1":"red","color2":"rgba(0,0,255,0.8)","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 切角边框 `datav-border-5`

- **分类**：装饰组件
- **说明**：切角边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| reverse | 反转方向 | toggle | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":5,"color1":"rgba(255,255,255,0.35)","color2":"rgba(255,255,255,0.20)","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 三角角标边框 `datav-border-6`

- **分类**：装饰组件
- **说明**：三角角标边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":6,"color1":"rgba(255,255,255,0.35)","color2":"gray","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 光晕边框 `datav-border-7`

- **分类**：装饰组件
- **说明**：光晕边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色(光晕+边框+外角) | color | 可直写 |  |  |
| color2 | 副色(内角) | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":7,"color1":"rgba(128,128,128,0.3)","color2":"rgba(128,128,128,0.5)","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 流光边框 `datav-border-8`

- **分类**：装饰组件
- **说明**：流光边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色(静态底边) | color | 可直写 |  |  |
| color2 | 副色(流光高亮) | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| reverse | 反转追光方向 | toggle | 可直写 |  |  |
| dur | 流光周期(秒) | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":8,"color1":"#235fa7","color2":"#4fd2dd","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 微光边框 `datav-border-9`

- **分类**：装饰组件
- **说明**：微光边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色(渐变深底) | color | 可直写 |  |  |
| color2 | 副色(渐变高光) | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":9,"color1":"#11eefd","color2":"#0078d2","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 钻石角标边框 `datav-border-10`

- **分类**：装饰组件
- **说明**：钻石角标边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":10,"color1":"#1d48c4","color2":"#d3e1f8","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 金箔雕花边框 `datav-border-11`

- **分类**：装饰组件
- **说明**：四周带雕花卷曲装饰的标题边框（继承自 SVG 参考，标题位置可灵活调整）
- **默认尺寸**：500 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| reverse | 反转方向 | toggle | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":11,"color1":"#e1b86c","color2":"#8c5c00","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 扫描边框 `datav-border-12`

- **分类**：装饰组件
- **说明**：扫描边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":12,"color1":"#2e6099","color2":"#7ce7fd","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 折线角标边框 `datav-border-13`

- **分类**：装饰组件
- **说明**：折线角标边框
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| padding | 内边距 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"border","datavIndex":13,"color1":"#6586ec","color2":"#2cf7fe","backgroundColor":"transparent","opacity":1,"strokeWidth":1,"padding":0,"borderRadius":0,"reverse":false,"dur":3,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 点阵装饰 `datav-decoration-1`

- **分类**：装饰组件
- **说明**：点阵装饰
- **默认尺寸**：400 × 50
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":1,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#fff","color2":"#0de7c2","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 扫描线装饰 `datav-decoration-2`

- **分类**：装饰组件
- **说明**：扫描线装饰
- **默认尺寸**：400 × 6
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| reverse | 反转方向 | toggle | 可直写 |  |  |
| dur | 动画时长(秒) | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":2,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":6,"color1":"#3faacb","color2":"#fff","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 闪烁点阵装饰 `datav-decoration-3`

- **分类**：装饰组件
- **说明**：闪烁点阵装饰
- **默认尺寸**：400 × 35
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":3,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#7acaec","color2":"transparent","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 渐变边框装饰 `datav-decoration-4`

- **分类**：装饰组件
- **说明**：渐变边框装饰
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| reverse | 反转方向 | toggle | 可直写 |  |  |
| dur | 动画时长(秒) | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":4,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"rgba(255,255,255,0.3)","color2":"rgba(255,255,255,0.3)","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 折线装饰 `datav-decoration-5`

- **分类**：装饰组件
- **说明**：折线装饰
- **默认尺寸**：400 × 60
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| dur | 动画时长(秒) | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":5,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":1.2,"color1":"#3f96a5","color2":"#3f96a5","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 柱状跳动装饰 `datav-decoration-6`

- **分类**：装饰组件
- **说明**：柱状跳动装饰
- **默认尺寸**：400 × 35
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":6,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#7acaec","color2":"#7acaec","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 双翼装饰 `datav-decoration-7`

- **分类**：装饰组件
- **说明**：双翼装饰（左右对角张开 + 中间弧形带）
- **默认尺寸**：540 × 180
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":7,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#FF0000","color2":"#750000","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 缠枝纹饰带 `datav-decoration-8`

- **分类**：装饰组件
- **说明**：缠枝纹饰带（徽章形双环 + 四角缠枝纹）
- **默认尺寸**：300 × 50
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":8,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#C89F49","color2":"#C89F49","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 流光飘带 `datav-decoration-9`

- **分类**：装饰组件
- **说明**：流光飘带（细弧放射 + 金色渐变上下水流动）
- **默认尺寸**：300 × 450
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| dur | 动画时长(秒) | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":9,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#8C5C00","color2":"#FFE680","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 雕花边框 `datav-decoration-10`

- **分类**：装饰组件
- **说明**：雕花边框（4 角花 + 左/右各 3 边花，矩形装饰）
- **默认尺寸**：300 × 450
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":10,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#00AEEF","color2":"rgba(0,174,239,0.3)","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 金色卷草花纹边框 `datav-decoration-11`

- **分类**：装饰组件
- **说明**：金色卷草花纹边框（对角线 L 形饰带 + 右上左下卷草花纹，参考古典金箔雕花风格）
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| reverse | 反转方向 | toggle | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":11,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#C89F49","color2":"#8c5c00","animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

#### 雷达装饰 `datav-decoration-12`

- **分类**：装饰组件
- **说明**：雷达装饰
- **默认尺寸**：200 × 200
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| color1 | 主色 | color | 可直写 |  |  |
| color2 | 副色 | color | 可直写 |  |  |
| opacity | 透明度 | slider | 可直写 |  |  |
| strokeWidth | 线条粗细 | slider | 可直写 |  |  |
| scanDur | 扫描时长(秒) | number | 可直写 |  |  |
| haloDur | 光晕时长(秒) | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| animation | 动画 | select | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| lineEffect | 线条效果 | select | 可直写 |  |  |
| lineEffectColor | 效果颜色 | color | 可直写 |  |  |
| lineEffectIntensity | 效果强度 | number | 可直写 |  |  |
| lineEffectSpeed | 效果速度(ms) | number | 可直写 |  |  |
| lineEffectWidth | 效果线宽 | number | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"datavKind":"decoration","datavIndex":12,"opacity":1,"strokeWidth":1,"borderRadius":0,"reverse":false,"dur":3,"color1":"#2783ce","color2":"#2cf7fe","scanDur":3,"haloDur":2,"animation":"none","animationDuration":2000,"lineEffect":"none","lineEffectColor":"","lineEffectIntensity":4,"lineEffectSpeed":2000,"lineEffectWidth":0}
```

### 分类：ccat_chart（6）

#### 柱状图 `echart-bar`

- **分类**：图表组件
- **说明**：ECharts 柱状图，支持纵向/横向、渐变、圆角等配置
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| chartApiMapper | 接口数据映射 | chart-api-mapper | 勿凭空造 |  | 把后端任意返回的 JSON 对应到图表：拉回来自动认，看一眼预览对不对，不对再点两下改 |
| multiSeries | 图表数据 | series-values | 写前读实例 |  |  |
| orientation | 方向 | select | 可直写 |  |  |
| showXAxis | 显示 X 轴 | toggle | 可直写 |  |  |
| xAxisName | X 轴名称 | text | 可直写 |  |  |
| axisLabelRotate | 类目标签旋转 | number | 可直写 |  |  |
| catLabelColor | 类目轴标签颜色 | color | 可直写 |  |  |
| showYAxis | 显示 Y 轴 | toggle | 可直写 |  |  |
| yAxisName | Y 轴名称 | text | 可直写 |  |  |
| yAxisMin | 数值轴最小值 | number | 可直写 |  |  |
| yAxisMax | 数值轴最大值 | number | 可直写 |  |  |
| showSplitLine | 显示分隔线（数值轴网格） | toggle | 可直写 |  |  |
| valueLabelColor | 数值轴标签颜色 | color | 可直写 |  |  |
| barLayout | 布局方式 | select | 可直写 |  |  |
| barWidth | 柱宽 | text | 可直写 |  |  |
| barGap | 柱间距 | text | 可直写 |  |  |
| barCategoryGap | 类目间距 | text | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| gradient | 渐变色 | toggle | 可直写 |  |  |
| barColor | 默认柱体颜色 | color | 可直写 |  |  |
| showBackground | 显示背景条 | toggle | 可直写 |  |  |
| barBgColor | 背景条颜色 | color | 可直写 |  |  |
| showBorder | 外框描边 | toggle | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| showLabel | 显示标签 | toggle | 可直写 |  |  |
| labelPosition | 标签位置 | select | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  |  |
| labelFontSize | 标签字号 | number | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| titlePosition | 标题位置 | select | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| showLegend | 显示图例 | toggle | 可直写 |  |  |
| legendPosition | 图例位置 | select | 可直写 |  |  |
| showTooltip | 显示提示框 | toggle | 可直写 |  |  |
| tooltipTrigger | 触发方式 | select | 可直写 |  |  |
| legendColor | 图例颜色 | color | 可直写 |  |  |
| legendFontSize | 图例字号 | number | 可直写 |  |  |
| showDataZoom | 数据缩放 | toggle | 可直写 |  |  |
| dataZoomType | 缩放方式 | select | 可直写 |  |  |
| theme | 主题 | select | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| showAnimation | 开启动画 | toggle | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| option | 自定义配置 | json | 写前读实例 |  |  |

**事件**：`点击`、`数据更新`
**动作**：`更新数据`

**默认配置（defaultConfig）**

```json
{"theme":"dark","orientation":"vertical","categories":["Mon","Tue","Wed","Thu","Fri","Sat","Sun"],"values":[120,200,150,80,70,110,130],"seriesName":"数据","barWidth":"45%","borderRadius":4,"showLabel":false,"gradient":true,"showBorder":false,"borderWidth":14,"borderColor":"#00c1de","showXAxis":true,"showYAxis":true,"showSplitLine":true,"showTooltip":true,"showAnimation":true,"titlePosition":"top-center"}
```

#### 基础折线图 `echart-line`

- **分类**：图表组件
- **说明**：多系列趋势折线，支持平滑、数据点、面积填充、阶梯线与堆叠
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| chartApiMapper | 接口数据映射 | chart-api-mapper | 勿凭空造 |  | 把后端任意返回的 JSON 对应到图表：拉回来自动认，看一眼预览对不对，不对再点两下改 |
| multiSeries | 图表数据 | series-values | 写前读实例 |  |  |
| xAxisType | X 轴类型 | select | 可直写 |  | 横轴是「周一/周二」这种格子就选类目；是真实时间点就选时间轴 |
| xAxisName | X 轴名称 | text | 可直写 |  |  |
| xAxisLabelRotate | 类目标签旋转 | number | 可直写 |  | 类目太长时转 30°~45° 避免叠字 |
| yAxisType | Y 轴类型 | select | 可直写 |  |  |
| yAxisName | Y 轴名称 | text | 可直写 |  |  |
| yAxisMin | 数值轴最小值 | number | 可直写 |  | 留空 = 按数据自动定范围；想让线不贴底就填 0 |
| yAxisMax | 数值轴最大值 | number | 可直写 |  |  |
| showXAxis | 显示 X 轴 | toggle | 可直写 |  |  |
| showYAxis | 显示 Y 轴 | toggle | 可直写 |  |  |
| catLabelColor | 类目轴标签颜色 | color | 可直写 |  |  |
| valueLabelColor | 数值轴标签颜色 | color | 可直写 |  |  |
| showSplitLine | 显示分隔线（数值轴网格） | toggle | 可直写 |  |  |
| stack | 堆叠方式 | select | 可直写 |  | 百分比堆叠只在画面上归一，不改你填的数据 |
| smooth | 平滑曲线 | toggle | 可直写 |  |  |
| lineWidth | 线条宽度 | number | 可直写 |  |  |
| lineType | 线条类型 | select | 可直写 |  |  |
| lineColor | 线条颜色 | color | 可直写 |  | 留空 = 按调色板逐系列配色；填了则覆盖所有没单独配色的线 |
| showSymbol | 显示数据点 | toggle | 可直写 |  |  |
| symbolType | 点形状 | select | 可直写 |  |  |
| symbolSize | 点大小 | number | 可直写 |  |  |
| areaStyle | 面积填充 | toggle | 可直写 |  | 线下填色：读「量的大小」比读走势更直观 |
| areaOpacity | 面积透明度 | number | 可直写 |  | 0 = 全透明，1 = 实心；多条线叠着看时调低一点才看得清 |
| step | 阶梯线 | select | 可直写 |  | 阶梯状变化（电价、汇率生效时刻）用平阶线才不会读出中间值 |
| connectNulls | 空值连线 | toggle | 可直写 |  | 数据里有空洞时，默认断成两段；开启后跨过空洞连一条线 |
| showLabel | 显示数值标签 | toggle | 可直写 |  | 打开后在每个数据位上画出数值/名称 |
| labelPosition | 标签位置 | select | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  |  |
| labelFontSize | 标签字号 | number | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| titlePosition | 标题位置 | select | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| showLegend | 显示图例 | toggle | 可直写 |  |  |
| legendPosition | 图例位置 | select | 可直写 |  |  |
| legendColor | 图例颜色 | color | 可直写 |  |  |
| legendFontSize | 图例字号 | number | 可直写 |  |  |
| showTooltip | 显示提示框 | toggle | 可直写 |  |  |
| tooltipTrigger | 触发方式 | select | 可直写 |  |  |
| showDataZoom | 数据缩放 | toggle | 可直写 |  |  |
| dataZoomType | 缩放方式 | select | 可直写 |  |  |
| theme | 主题 | select | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| showAnimation | 开启动画 | toggle | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| option | 自定义配置 | json | 写前读实例 |  |  |

**事件**：`点击`
**动作**：`更新数据`

**默认配置（defaultConfig）**

```json
{"theme":"dark","smooth":false,"areaStyle":false,"areaOpacity":0.25,"stack":"","showSymbol":true,"symbolType":"circle","symbolSize":6,"lineWidth":2,"lineType":"solid","xAxisType":"category","yAxisType":"value","showXAxis":true,"showYAxis":true,"showSplitLine":true,"showTooltip":true,"showAnimation":true,"titlePosition":"top-center","seriesNames":["今年","去年"],"seriesData":[[120,200,150,80,170,230,190],[90,140,110,130,160,150,170]],"xAxisData":["Mon","Tue","Wed","Thu","Fri","Sat","Sun"]}
```

#### 饼图 `echart-pie`

- **分类**：图表组件
- **说明**：ECharts 饼图，支持南丁格尔玫瑰图、环形图
- **默认尺寸**：350 × 300
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| chartApiMapper | 接口数据映射 | chart-api-mapper | 勿凭空造 |  | 把后端任意返回的 JSON 对应到图表：拉回来自动认，看一眼预览对不对，不对再点两下改 |
| pieData | 扇区数据 | category-values | 写前读实例 |  |  |
| roseType | 玫瑰图 | select | 可直写 |  |  |
| radiusInner | 内半径(%) | number | 可直写 |  | 0 = 实心饼；>0 = 环形图 |
| radiusOuter | 外半径(%) | number | 可直写 |  |  |
| centerX | 圆心横向(%) | number | 可直写 |  |  |
| centerY | 圆心纵向(%) | number | 可直写 |  |  |
| startAngle | 起始角度 | number | 可直写 |  | 第一块扇区的起始角，默认 90（正上方顺时针） |
| minAngle | 最小扇区角度 | number | 可直写 |  | 数值很小的项也不会被压成看不见的一条线 |
| padAngle | 扇区间隙角度 | number | 可直写 |  |  |
| selectedMode | 点击分离扇区 | toggle | 可直写 |  |  |
| selectedOffset | 分离距离(px) | number | 可直写 |  |  |
| pieColor | 统一扇区颜色 | color | 可直写 |  | 给所有扇区上同一个颜色；留色 = 按工业色板逐扇区循环。「扇区数据」里单独选过色的扇区以那一色为准 |
| borderRadius | 扇区圆角 | number | 可直写 |  |  |
| borderWidth | 扇区描边宽度 | number | 可直写 |  |  |
| borderColor | 扇区描边颜色 | color | 可直写 |  |  |
| shadowBlur | 扇区阴影模糊 | number | 可直写 |  | 0 = 无阴影；留空 = 暗色 10 / 亮色 4 |
| shadowColor | 扇区阴影颜色 | color | 可直写 |  |  |
| showLabel | 显示标签 | toggle | 可直写 |  |  |
| labelPosition | 标签位置 | select | 可直写 |  |  |
| labelFormatter | 标签内容 | select | 可直写 |  |  |
| labelColor | 标签颜色 | color | 可直写 |  |  |
| labelFontSize | 标签字号 | number | 可直写 |  |  |
| showLabelLine | 显示标签引导线 | toggle | 可直写 |  |  |
| labelLineColor | 引导线颜色 | color | 可直写 |  |  |
| labelLineLength | 引导线第一段 | number | 可直写 |  |  |
| labelLineLength2 | 引导线第二段 | number | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| titlePosition | 标题位置 | select | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| showLegend | 显示图例 | toggle | 可直写 |  |  |
| legendPosition | 图例位置 | select | 可直写 |  |  |
| legendColor | 图例颜色 | color | 可直写 |  |  |
| legendFontSize | 图例字号 | number | 可直写 |  |  |
| showTooltip | 显示提示框 | toggle | 可直写 |  |  |
| tooltipTrigger | 触发方式 | select | 可直写 |  |  |
| theme | 主题 | select | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| showAnimation | 开启动画 | toggle | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| option | 自定义配置 | json | 写前读实例 |  |  |

**事件**：`点击`
**动作**：`更新数据`

**默认配置（defaultConfig）**

```json
{"theme":"dark","categories":["A","B","C","D","E"],"values":[1048,735,580,484,300],"roseType":false,"radiusInner":35,"radiusOuter":65,"centerX":50,"centerY":50,"showLabel":true,"labelPosition":"outside","borderRadius":6,"borderWidth":2,"showLegend":true,"legendPosition":"bottom-center","showTooltip":true,"showAnimation":true,"titlePosition":"top-center"}
```

#### 散点图 `echart-scatter`

- **分类**：图表组件
- **说明**：ECharts 散点图，用于数据分布与相关性分析；支持第三维度气泡大小
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| chartApiMapper | 接口数据映射 | chart-api-mapper | 勿凭空造 |  | 把后端任意返回的 JSON 对应到图表：拉回来自动认，看一眼预览对不对，不对再点两下改 |
| scatterData | 散点数据 | category-values | 写前读实例 |  |  |
| seriesName | 系列名 | text | 可直写 |  |  |
| xAxisType | X 轴类型 | select | 可直写 |  |  |
| xAxisData | 类目轴刻度标签 | list-editor | 写前读实例 |  | 任一轴切成「类目轴」时按顺序作为该轴的刻度标签；老写法是 JSON 数组，一样读得出来 |
| ↳ v | 刻度标签 | text | 可直写 | "" |  |
| xAxisName | X 轴名称 | text | 可直写 |  |  |
| showXAxis | 显示 X 轴 | toggle | 可直写 |  |  |
| xAxisMin | X 轴最小值 | number | 可直写 |  |  |
| xAxisMax | X 轴最大值 | number | 可直写 |  |  |
| xAxisLabelColor | X 轴标签颜色 | color | 可直写 |  |  |
| axisLabelRotate | X 轴标签旋转 | number | 可直写 |  |  |
| yAxisType | Y 轴类型 | select | 可直写 |  |  |
| yAxisName | Y 轴名称 | text | 可直写 |  |  |
| showYAxis | 显示 Y 轴 | toggle | 可直写 |  |  |
| yAxisMin | Y 轴最小值 | number | 可直写 |  |  |
| yAxisMax | Y 轴最大值 | number | 可直写 |  |  |
| yAxisLabelColor | Y 轴标签颜色 | color | 可直写 |  |  |
| showSplitLine | 显示分隔线（网格） | toggle | 可直写 |  |  |
| symbolType | 点形状 | select | 可直写 |  |  |
| symbolSize | 点大小 | number | 可直写 |  |  |
| sizeFromValue | 按数值缩放点大小（气泡） | toggle | 可直写 |  | 开：数据每项第 3 位数值决定点大小（需在数据 JSON 里写 [x,y,数值]） |
| bubbleFactor | 气泡缩放倍率 | number | 可直写 |  |  |
| itemColor | 点填充色 | color | 可直写 |  | 留空 = 主题主色 |
| itemOpacity | 点透明度 | slider | 可直写 | 1 |  |
| itemBorderWidth | 点描边宽度 | number | 可直写 |  |  |
| itemBorderColor | 点描边颜色 | color | 可直写 |  |  |
| showLabel | 显示数值标签 | toggle | 可直写 |  | 打开后在每个数据位上画出数值/名称 |
| labelPosition | 标签位置 | select | 可直写 |  |  |
| labelContent | 标签内容 | select | 可直写 |  | 这一项决定每个标签上打的是哪个数（列表第一项就是只开开关时的画面） |
| labelColor | 标签颜色 | color | 可直写 |  |  |
| labelFontSize | 标签字号 | number | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| titlePosition | 标题位置 | select | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| showLegend | 显示图例 | toggle | 可直写 |  |  |
| legendPosition | 图例位置 | select | 可直写 |  |  |
| showTooltip | 显示提示框 | toggle | 可直写 |  |  |
| tooltipTrigger | 触发方式 | select | 可直写 |  |  |
| legendColor | 图例颜色 | color | 可直写 |  |  |
| legendFontSize | 图例字号 | number | 可直写 |  |  |
| showDataZoom | 数据缩放 | toggle | 可直写 |  |  |
| dataZoomType | 缩放方式 | select | 可直写 |  |  |
| theme | 主题 | select | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| showAnimation | 开启动画 | toggle | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| option | 自定义配置 | json | 写前读实例 |  |  |

**事件**：`点击`
**动作**：`更新数据`

**默认配置（defaultConfig）**

```json
{"theme":"dark","categories":[10,8,13,9,11,14,6,4,12,7],"values":[8.04,6.95,7.58,8.81,8.33,9.96,7.24,4.26,10.84,4.82],"seriesName":"散点","symbolSize":10,"symbolType":"circle","xAxisType":"value","yAxisType":"value","showXAxis":true,"showYAxis":true,"showSplitLine":true,"showTooltip":true,"showAnimation":true,"titlePosition":"top-center"}
```

#### 雷达图 `echart-radar`

- **分类**：图表组件
- **说明**：ECharts 雷达图，多维度指标对比
- **默认尺寸**：350 × 300
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| chartApiMapper | 接口数据映射 | chart-api-mapper | 勿凭空造 |  | 把后端任意返回的 JSON 对应到图表：拉回来自动认，看一眼预览对不对，不对再点两下改 |
| multiSeries | 图表数据 | series-values | 写前读实例 |  |  |
| radarIndicatorMax | 指标上限 | number | 可直写 |  | 所有指标共用同一上限（历史 JSON indicator 里逐项写的 max 优先） |
| radarShape | 雷达形状 | select | 可直写 |  |  |
| splitNumber | 网格层数 | number | 可直写 |  |  |
| radarRadius | 半径(%) | number | 可直写 |  |  |
| centerX | 圆心横向(%) | number | 可直写 |  |  |
| centerY | 圆心纵向(%) | number | 可直写 |  |  |
| startAngle | 起始角度 | number | 可直写 |  | 第一个指标轴的角度，默认 90（正上方） |
| showRadarAxisLine | 显示辐轴线 | toggle | 可直写 |  |  |
| radarAxisLineColor | 辐轴线颜色 | color | 可直写 |  |  |
| showSplitLine | 显示网格环 | toggle | 可直写 |  |  |
| splitLineColor | 网格环颜色 | color | 可直写 |  |  |
| showSplitArea | 网格交替底色 | toggle | 可直写 |  |  |
| axisNameColor | 指标名颜色 | color | 可直写 |  |  |
| axisNameFontSize | 指标名字号 | number | 可直写 |  |  |
| axisNameGap | 指标名间距 | number | 可直写 |  |  |
| radarLineWidth | 线条宽度 | number | 可直写 |  |  |
| radarLineType | 线条类型 | select | 可直写 |  |  |
| showArea | 面积填充 | toggle | 可直写 |  |  |
| areaOpacity | 填充透明度 | slider | 可直写 | 0.125 | 暗色主题未调过时的实际缺省 0.125、亮色 0.09；拖过之后对所有系列生效 |
| showSymbol | 显示数据点 | toggle | 可直写 |  |  |
| symbolType | 点形状 | select | 可直写 |  |  |
| symbolSize | 点大小 | number | 可直写 |  |  |
| showLabel | 显示各指标数值 | toggle | 可直写 |  | 打开后在每个数据位上画出数值/名称 |
| labelColor | 数值颜色 | color | 可直写 |  |  |
| labelFontSize | 数值字号 | number | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| titlePosition | 标题位置 | select | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| showLegend | 显示图例 | toggle | 可直写 |  |  |
| legendPosition | 图例位置 | select | 可直写 |  |  |
| legendColor | 图例颜色 | color | 可直写 |  |  |
| legendFontSize | 图例字号 | number | 可直写 |  |  |
| showTooltip | 显示提示框 | toggle | 可直写 |  |  |
| tooltipTrigger | 触发方式 | select | 可直写 |  |  |
| theme | 主题 | select | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| showAnimation | 开启动画 | toggle | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| option | 自定义配置 | json | 写前读实例 |  |  |

**事件**：`点击`
**动作**：`更新数据`

**默认配置（defaultConfig）**

```json
{"theme":"dark","categories":["Sales","Admin","Tech","Support","Dev","Marketing"],"values":[[80,70,90,60,85,75],[60,80,65,90,70,85]],"seriesName":["预算","实际"],"radarIndicatorMax":100,"radarShape":"polygon","splitNumber":5,"radarRadius":65,"centerX":50,"centerY":48,"showSplitLine":true,"showSplitArea":true,"showRadarAxisLine":true,"showArea":true,"showSymbol":true,"showLegend":true,"showTooltip":true,"showAnimation":true,"titlePosition":"top-center"}
```

#### 基础仪表盘 `echart-gauge-basic`

- **分类**：图表组件
- **说明**：通用仪表盘，支持自定义范围、单位、颜色
- **默认尺寸**：250 × 220
- **能力**：resizable/draggable/connectable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| dataSourceId | 数据源 | datasource | 勿凭空造 |  |  |
| dataMode | 数据模式 | select | 可直写 |  | 静态：固定值；实时：绑定数据源设备字段；API：从接口拉取数值 |
| dataField | 数据字段 | datafield | 勿凭空造 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  | 静态模式下用作图表数据集；留空沿用组件自带的静态字段 |
| apiUrl | API 地址 | text | 可直写 |  |  |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiHeaders | 请求头(JSON) | text | 可直写 |  |  |
| apiBody | 请求体(JSON) | text | 可直写 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 | 0 | 0 = 仅首次拉取 |
| apiDataPath | 数据路径 | text | 可直写 |  | 从 JSON 响应取值的路径 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| chartApiMapper | 接口数据映射 | chart-api-mapper | 勿凭空造 |  | 把后端任意返回的 JSON 对应到图表：拉回来自动认，看一眼预览对不对，不对再点两下改 |
| value | 当前值 | number | 可直写 |  | 静态与接口模式下的出厂读数（接口没回来时指针停在这里） |
| min | 最小值 | number | 可直写 |  |  |
| max | 最大值 | number | 可直写 |  |  |
| unit | 单位 | text | 可直写 |  | 跟在读数后面的单位文字；选了「传感器预设」会被预设的单位覆盖 |
| gaugeName | 仪表名称 | text | 可直写 |  | 写在读数下方的名称，留空不显示 |
| splitNumber | 分割段数 | number | 可直写 |  |  |
| showPointer | 显示指针 | toggle | 可直写 |  |  |
| showProgress | 显示进度条 | toggle | 可直写 |  |  |
| progressWidth | 进度条宽度 | number | 可直写 |  |  |
| pointerWidth | 指针宽度 | number | 可直写 |  |  |
| startAngle | 起始角度 | number | 可直写 |  |  |
| endAngle | 结束角度 | number | 可直写 |  |  |
| gaugeStyle | 风格 | select | 可直写 |  |  |
| sensorPreset | 传感器预设 | select | 可直写 |  | 选中后量程/单位/色段按工业现场参数覆盖手填值 |
| radius | 半径 | text | 可直写 |  |  |
| centerX | 圆心横向(%) | number | 可直写 |  |  |
| centerY | 圆心纵向(%) | number | 可直写 |  |  |
| showDetail | 显示读数 | toggle | 可直写 | true | 表盘中央那个大数字；关掉后单位与数值都不再写出 |
| detailOffsetY | 读数纵向偏移(%) | number | 可直写 |  | 相对半径的百分比：0 = 表心，正数往下。留空 = 按风格（工业 0% / 现代 50%） |
| detailColor | 读数颜色 | color | 可直写 |  | 留空 = 按主题（暗色白 / 亮色深灰） |
| detailFontSize | 读数字号 | number | 可直写 |  | 留空 = 按画布尺寸自动缩放 |
| showGaugeName | 显示仪表名称 | toggle | 可直写 | true | 关掉后即使填了名称也不显示（不用清空文字） |
| gaugeNameOffsetY | 名称纵向偏移(%) | number | 可直写 |  | 相对半径的百分比。留空 = 按风格（工业 100% / 现代 80%） |
| gaugeNameColor | 名称颜色 | color | 可直写 |  | 留空 = 按主题 |
| gaugeNameFontSize | 名称字号 | number | 可直写 |  | 留空 = 按画布尺寸自动缩放 |
| scaleLabelMode | 刻度数字 | select | 可直写 |  | 工业分段色环出厂不写刻度数字、现代渐变环出厂写；选「跟随风格」就是各自出厂观感 |
| scaleLabelColor | 刻度数字颜色 | color | 可直写 |  | 留空 = 按主题（暗色半透白 / 亮色灰） |
| scaleLabelFontSize | 刻度数字字号 | number | 可直写 |  | 留空 = 按画布尺寸自动缩放 |
| scaleLabelOffset | 刻度数字距环距离(px) | number | 可直写 |  | 留空 = 按画布尺寸自动 |
| showScaleLine | 显示分段线 | toggle | 可直写 | true | 色环上按「分割段数」画出的长线；关掉后只剩色环本身 |
| showScaleTick | 显示细分刻度 | toggle | 可直写 | true | 两段之间的短刻度线；大屏字密集时关掉能让表盘更干净 |
| title | 标题 | text | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| titlePosition | 标题位置 | select | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| showLegend | 显示图例 | toggle | 可直写 |  |  |
| legendPosition | 图例位置 | select | 可直写 |  |  |
| legendColor | 图例颜色 | color | 可直写 |  |  |
| legendFontSize | 图例字号 | number | 可直写 |  |  |
| showTooltip | 显示提示框 | toggle | 可直写 |  |  |
| tooltipTrigger | 触发方式 | select | 可直写 |  |  |
| theme | 主题 | select | 可直写 |  |  |
| backgroundColor | 背景色 | color | 可直写 |  |  |
| showAnimation | 开启动画 | toggle | 可直写 |  |  |
| animationDuration | 动画时长(ms) | number | 可直写 |  |  |
| option | 自定义配置 | json | 写前读实例 |  |  |

**事件**：`点击`、`值变化`
**动作**：`更新数据`

**默认配置（defaultConfig）**

```json
{"theme":"dark","gaugeStyle":"modern","value":68,"min":0,"max":100,"unit":"","gaugeName":"","splitNumber":10,"showPointer":true,"showProgress":true,"progressWidth":18,"pointerWidth":4,"startAngle":220,"endAngle":-40,"dataSourceId":"","dataMode":"static","dataField":"","staticData":"","centerX":50,"centerY":60,"showTooltip":true,"showAnimation":true,"titlePosition":"top-center"}
```

### 分类：ccat_table（3）

#### 表格 `table`

- **分类**：表格组件
- **说明**：结构化数据表格：列定义模型（字段/类型/宽度/对齐）、对象数组数据、斑马纹/边框/密度/悬浮高亮/固定表头/空态，支持静态或接口动态数据；兼容旧版逗号分隔表头
- **默认尺寸**：500 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| showHeader | 显示表头 | toggle | 可直写 |  |  |
| tableData | 表格数据 | table-editor | 写前读实例 |  | 列定义与数据行统一管理：添加列自动同步到所有行，添加行自动按列定义填充空单元格 |
| columnDefs | 列定义（旧版兼容） | list-editor | 写前读实例 |  | 新版请用「表格数据」替代 |
| ↳ field | 字段名 | text | 可直写 |  |  |
| ↳ header | 列标题 | text | 可直写 |  |  |
| ↳ type | 数据类型 | select | 可直写 | "text" |  |
| ↳ options | 选项（逗号分隔） | text | 可直写 |  | 仅下拉（select）类型生效 |
| ↳ width | 列宽 | text | 可直写 |  |  |
| ↳ align | 对齐 | select | 可直写 | "left" |  |
| ↳ sortable | 允许排序 | toggle | 可直写 | true |  |
| ↳ visible | 显示 | toggle | 可直写 | true |  |
| ↳ editable | 可编辑 | toggle | 可直写 | true | 仅编辑型类型（文本/数字/日期/布尔/下拉）生效 |
| data | 数据（旧版兼容） | json-data | 写前读实例 |  | 新版请用「表格数据」替代 |
| columnStyles | 列样式覆盖（旧版兼容） | json-data | 写前读实例 |  | 新版请用「表格数据」替代 |
| headers | 表头（旧版兼容） | text | 可直写 |  | 逗号分隔。推荐用「表格数据」替代 |
| rows | 行数据（旧版兼容） | textarea | 可直写 |  | 每行一个记录，列之间用英文逗号分隔。推荐用「表格数据」替代 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiColumns | API 列识别 | api-columns-picker | 勿凭空造 |  | 获取接口返回数据自动识别字段：勾选 = 显示该列；下拉 = 单元格渲染形态。结果写入「表格数据」的列定义（可在其中继续微调列标题/宽度/对齐） |
| headerBgColor | 表头背景色 | color | 可直写 |  |  |
| headerColor | 表头文字颜色 | color | 可直写 |  |  |
| headerFontSize | 表头字号 | number | 可直写 |  |  |
| headerFontWeight | 表头字重 | select | 可直写 |  |  |
| headerHeight | 表头高度 | number | 可直写 |  | 0 = 随内容自适应 |
| rowColor | 行文字颜色 | color | 可直写 |  |  |
| rowFontSize | 行字号 | number | 可直写 |  |  |
| rowHeight | 行高 | number | 可直写 |  |  |
| density | 密度 | select | 可直写 |  | 影响单元格默认内边距；显式配置「单元格内边距」时以其为准 |
| cellPadY | 单元格纵向内边距 | number | 可直写 |  |  |
| cellPadX | 单元格横向内边距 | number | 可直写 |  |  |
| stripeEnabled | 斑马纹 | toggle | 可直写 |  |  |
| stripeColor | 斑马纹颜色 | color | 可直写 |  |  |
| borderEnabled | 显示边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框线型 | select | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| rowFilters | 行过滤规则 | row-filters | 写前读实例 |  | 按字段值筛选行，多条规则需同时满足。字段下拉来自列定义（接口模式先用「API 列识别」获取字段）；规则在编辑区与发布端行为一致 |
| showSearch | 显示搜索框 | toggle | 可直写 |  | 在表格顶部显示实时搜索输入框，按任意列内容过滤 |
| searchPlaceholder | 搜索占位文字 | text | 可直写 |  |  |
| rowHoverEnabled | 行悬浮高亮 | toggle | 可直写 |  |  |
| rowHoverBg | 悬浮背景色 | color | 可直写 |  |  |
| stickyHeader | 固定表头 | toggle | 可直写 |  | 纵向滚动时表头保持在顶部 |
| showPagination | 显示分页 | toggle | 可直写 |  | 在表格底部显示分页控件（页码导航、每页条数、快速跳转） |
| pageSize | 每页条数 | number | 可直写 |  |  |
| showPageSizeOptions | 显示每页条数选择 | toggle | 可直写 |  |  |
| showQuickJumper | 快速跳转 | toggle | 可直写 |  | 分页栏显示「跳至 [页码] 页」；输入后回车或点到别处即跳转，超出范围的页码自动夹到有效范围 |
| pagerGoButton | 跳转按钮 | toggle | 可直写 |  | 快速跳转输入框旁显示「跳」按钮；不开也能回车或失焦跳转 |
| paginationMode | 分页来源 | select | 可直写 |  | 分页是表格的启动项（表格底部那条分页栏），不分页时整条隐藏 |
| pagingFetch | 翻页取数 | select | 可直写 |  | 选「接口分页」：翻页时把分页参数拼进请求重新取数（参数名可在下面两栏改，总数从响应里的 total/totalCount 等字段取） |
| pagerPageParam | 页码参数名 | text | 可直写 |  | 翻页时拼进请求的页码参数名，如 pageNum / current；留空用 page |
| pagerPageSizeParam | 条数参数名 | text | 可直写 |  | 翻页时拼进请求的每页条数参数名，如 size / pageSize；留空用 pageSize |
| pagerTotalField | 总条数取值路径 | text | 可直写 |  | 响应里总条数的取值路径（支持点路径，如 result.total）；留空按顶层 total/totalCount/totalElements/count 兜底。取不到时表格只能翻一页 —— 接口分页翻不动多半是这里 |
| pagerSize | 按钮尺寸 | select | 可直写 |  | 分页栏按钮边长与字号；默认档 26px/12px，与本次改造前观感一致 |
| pagerShape | 按钮形状 | select | 可直写 |  |  |
| pagerBorderRadius | 按钮圆角 | number | 可直写 |  | 按钮圆角（px）；形状选「圆形」时强制为边长的一半，此项自动隐藏 |
| pagerGap | 按钮间距 | number | 可直写 |  |  |
| pagerAlign | 分页栏对齐 | select | 可直写 |  |  |
| pagerMaxButtons | 最多页码数 | number | 可直写 |  | 页码区最多显示几项（含首尾页与省略号）；默认 5 |
| pagerColor | 主色（选中页底色） | color | 可直写 |  |  |
| pagerActiveTextColor | 选中页文字色 | color | 可直写 |  |  |
| pagerTextColor | 按钮文字色 | color | 可直写 |  |  |
| pagerTotalColor | 「共 N 条」与省略号色 | color | 可直写 |  |  |
| pagerTotalText | 总条数文案 | text | 可直写 |  | {n} 会替换成实际条数，如「共 {n} 条」「第 {n} 条数据」 |
| pagerBgColor | 分页栏背景色 | color | 可直写 |  |  |
| pagerBorderColor | 边框色 | color | 可直写 |  |  |
| pagerBorderEnabled | 显示按钮边框 | toggle | 可直写 |  |  |
| pagerHoverBg | 悬浮底色 | color | 可直写 |  |  |
| showRowSelection | 行选择（复选框） | toggle | 可直写 |  | 首列显示复选框，支持全选/单选/反选，选中变化时通过 row-selection-change 事件暴露选中行数据 |
| showRowExpand | 行展开详情 | toggle | 可直写 |  | 行首显示展开箭头，展开后显示详情行；与虚拟滚动互斥（开启虚拟滚动时忽略） |
| detailField | 详情字段名 | text | 可直写 |  | 行对象中承载详情的字段：对象→键值对列表，字符串→文本；该字段为空的行不显示箭头，如 [{"name":"苹果","detail":{"产地":"山东"}}] |
| editEnabled | 单元格编辑 | toggle | 可直写 |  | 开启后双击可编辑类型（文本/数字/日期/布尔/下拉）的单元格进入编辑态；编辑区仅本地预览，发布端按下方配置写回 |
| editApiUrl | 写回接口地址 | text | 可直写 |  | 留空 = 仅本地修改不写回服务器；请求体为 { 行主键: 值, 字段: 新值 }，认证注入与数据接口同口径 |
| editApiMethod | 写回方法 | select | 可直写 |  |  |
| editIdField | 行主键字段 | text | 可直写 |  | 写回请求体中标识行的字段名（行数据里应存在该字段），如 id |
| resizableColumns | 列宽拖拽 | toggle | 可直写 |  | 表头右侧出现拖拽手柄，拖动调整列宽（运行时交互，不写入列定义） |
| frozenColumns | 冻结列数 | number | 可直写 |  | 冻结前 N 列：横向滚动时这些列常驻左侧。被冻结列建议设置显式宽度以保证对齐 |
| virtualScroll | 虚拟滚动 | toggle | 可直写 |  | 大数据量（万行级）下仅渲染可视区行，大幅降低 DOM 与重绘成本；开启后忽略分页 |
| virtualScrollHeight | 滚动区高度 | number | 可直写 |  | 虚拟滚动模式下表格滚动区的高度（px），行超出时出现纵向滚动条 |
| exportCsv | 允许导出 CSV | toggle | 可直写 |  | 在表格顶部显示「导出 CSV」按钮，访客可将当前加载的数据下载为 CSV（带 BOM，Excel 中文不乱码） |
| emptyText | 空数据提示 | text | 可直写 |  |  |
| emptyColor | 空态文字颜色 | color | 可直写 |  |  |
| emptyBg | 空态背景色 | color | 可直写 |  |  |
| align | 文字对齐 | select | 可直写 |  |  |
| overflow | 内容溢出 | select | 可直写 |  |  |

**默认配置**：较长（1412 字符），见 companion JSON 的 `components.<type>.defaultConfig`。

#### 日历 `calendar`

- **分类**：表格组件
- **说明**：月视图日历：日期选择、今日高亮、周末区分、接口驱动的日期标记，单元格自适应填满
- **默认尺寸**：280 × 260
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| calendarBasic | 外观预设 / 日历外观 / 顶部 | calendar-basic-editor | 写前读实例 |  | 先选一套预设，再按需单独微调每一项 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| focusedDay | 单日设置 | calendar-day-editor | 写前读实例 |  | 在画布上点日历里的任意一天，这里就会只显示那天的设置 |
| marks | 日期标记 | list-editor | 写前读实例 |  | 逐条添加：选日期 → 填文字 → 选颜色。同一天可以加多条（每格最多显示 3 条） |
| ↳ date | 日期（点画布上那一天更快） | date | 可直写 | "" |  |
| ↳ label | 标记文字 | text | 可直写 |  |  |
| ↳ color | 标记颜色 | color | 可直写 | "" |  |
| markLabelMode | 标记样式 | select | 可直写 |  | 文字档显示每天第一个标记的 label；无 label 的标记仍画圆点 |
| markColor | 标记颜色 | color | 可直写 |  | 没配色的标记用这个颜色；单条标记自己配了颜色则以它为准 |
| cellOverrides | 每格自定义 | list-editor | 写前读实例 |  | 按日期单独设定某一格：提示文字、副提示、图标、背景、文字色、边框、字号。图标走选择器（只列发布端真收录的：celebration / cake / star / favorite / flag / event / today / flight…） |
| ↳ date | 日期（点画布上那一天更快） | date | 可直写 | "" |  |
| ↳ label | 提示文字 | text | 可直写 |  |  |
| ↳ subLabel | 副提示（可空） | text | 可直写 |  |  |
| ↳ icon | 图标 | icon-picker | 照抄实例 | "" | 留空 = 不显示图标；只列发布端真收录的图标 |
| ↳ bgColor | 格子背景 | color | 可直写 | "" |  |
| ↳ textColor | 文字颜色 | color | 可直写 | "" |  |
| ↳ borderColor | 边框颜色 | color | 可直写 | "" | 留空 = 不画边框 |
| ↳ fontSize | 日号字号 | number | 可直写 |  |  |
| ↳ labelFontSize | 提示文字字号 | number | 可直写 |  |  |
| ↳ iconSize | 图标尺寸 | number | 可直写 |  |  |
| showWeekNumber | 显示 ISO 周数 | toggle | 可直写 |  | 左侧加一列周数（1~53）。周一为一周之首，含 1 月 4 日的那周是第 1 周，所以有些年份有 53 周 |
| showAdjacentDays | 首尾补相邻月日期（无空白格） | toggle | 可直写 |  | 开: 首尾格显示上/下月日期（淡化显示），网格永远不留空白格; 关: 回到空白补齐的老行为 |
| adjacentOpacity | 相邻月日期淡化 | number | 可直写 |  | 上下月补位格的数字透明度（0.1~1，默认 0.45；=1 则和不补位的格子一样清楚） |
| showIntlDays | 标注国际重点日 | toggle | 可直写 |  | 元旦/情人节/愚人节/劳动节/母亲节/父亲节/万圣夜/平安夜/圣诞节/感恩节/复活节等国际通行节日；同一格出现自定义文字或标记文字时以它们优先。地区性节日不在这张表里（需要请走上面的每格自定义） |
| intlDayColor | 重点日提示文字色 | color | 可直写 |  | 国际重点日那行小字的颜色 |
| calendarGrid | 行高 / 线条 / 文字 | calendar-grid-editor | 写前读实例 |  | 每行高度、边框与网格线、日期与星期字号、星期栏配色 |
| dayColor | 日期颜色 | color | 可直写 |  |  |
| calendarColors | 周末 / 今天 / 选中 | calendar-color-editor | 写前读实例 |  | 按「组」配色：关掉某组开关，该组的效果就不画了 |

**默认配置（defaultConfig）**

```json
{"value":"","weekStartsOn":1,"locale":"zh","disabled":false,"showNav":true,"showTodayHighlight":true,"showWeekend":true,"showGridLines":true,"marks":"","markLabelMode":"dot","markColor":"#FF9800","showAdjacentDays":true,"showIntlDays":true,"intlDayColor":"rgba(255,255,255,0.62)","cellOverrides":"","showTodayButton":true,"headerColor":"#ffffff","headerBgColor":"rgba(255,255,255,0.08)","weekdayColor":"","dayColor":"rgba(255,255,255,0.75)","weekendColor":"rgba(255,255,255,0.45)","selectedBgColor":"#2196F3","selectedTextColor":"#ffffff","todayBorderColor":"#FF9800","todayBgColor":"transparent","gridLineColor":"rgba(255,255,255,0.08)","borderWidth":1,"borderColor":"rgba(255,255,255,0.15)","cellSize":"fill","fontSize":13,"headerFontSize":14,"weekdayFontSize":12,"borderRadius":6}
```

#### 描述列表 `descriptions`

- **分类**：表格组件
- **说明**：键值对详情展示：多列布局、水平/垂直排列、标签宽度与对齐、斑马纹、边框、接口动态数据
- **默认尺寸**：400 × 200
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| title | 标题 | text | 可直写 |  |  |
| items | 数据项 | list-editor | 写前读实例 |  | 逐条添加「标签 + 值」 |
| ↳ label | 标签 | text | 可直写 |  |  |
| ↳ value | 值 | text | 可直写 |  |  |
| ↳ color | 这条值的文字色 | color | 可直写 |  | 留空 = 跟随上方「值文字颜色」 |
| ↳ labelColor | 这条标签的文字色 | color | 可直写 |  | 留空 = 跟随上方「标签文字颜色」 |
| ↳ bg | 这条的背景色 | color | 可直写 |  | 留空 = 跟随全局（标签底色 / 斑马纹） |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| layout | 排列方向 | select | 可直写 |  |  |
| columns | 列数 | number | 可直写 |  |  |
| gap | 间距 | number | 可直写 |  |  |
| border | 显示边框 | toggle | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| labelWidth | 标签列宽度 | number | 可直写 |  | 0 = 自适应；仅水平布局生效 |
| labelAlign | 标签对齐 | select | 可直写 |  |  |
| valueAlign | 值对齐 | select | 可直写 |  |  |
| vAlign | 垂直对齐 | select | 可直写 |  | 内容块在组件框内的上下分布：顶（默认，贴顶，修 #32 拉伸副作用）/ 居中 / 底 |
| fontSize | 字号 | number | 可直写 |  |  |
| labelBgColor | 标签背景色 | color | 可直写 |  |  |
| labelColor | 标签文字颜色 | color | 可直写 |  |  |
| labelFontWeight | 标签字重 | number | 可直写 |  |  |
| valueColor | 值文字颜色 | color | 可直写 |  |  |
| striped | 隔行变色 | toggle | 可直写 |  |  |
| valueWrap | 值允许换行 | toggle | 可直写 |  | 关 = 过长时省略号截断（一行）；开 = 自动换行，行高变高 |
| labelSuffix | 标签后缀 | text | 可直写 |  | 每个标签后面追加的固定字符，如冒号 |
| show | 显示内容 | select | 可直写 |  |  |
| titleColor | 标题颜色 | color | 可直写 |  |  |
| titleFontSize | 标题字号 | number | 可直写 |  |  |
| titleGap | 标题与内容间距 | number | 可直写 |  |  |
| padX | 单元格左右内边距 | number | 可直写 |  |  |
| padY | 单元格上下内边距 | number | 可直写 |  |  |
| emptyText | 空数据提示 | text | 可直写 |  | 没有任何数据项时显示的提示文案（留空则保持空白） |
| emptyColor | 空态文字颜色 | color | 可直写 |  |  |
| emptyBg | 空态背景色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"items":"","title":"","columns":2,"layout":"horizontal","border":true,"striped":false,"labelWidth":0,"labelAlign":"left","valueAlign":"left","vAlign":"center","labelBgColor":"rgba(255,255,255,0.06)","labelColor":"rgba(255,255,255,0.5)","labelFontWeight":500,"valueColor":"rgba(255,255,255,0.85)","borderColor":"rgba(255,255,255,0.1)","fontSize":13,"titleColor":"rgba(255,255,255,0.9)","titleFontSize":15,"borderRadius":4,"gap":0,"emptyText":"","padX":10,"padY":6,"titleGap":8,"valueWrap":false,"labelSuffix":"","show":"both"}
```

### 分类：ccat_tree（5）

#### 树形控件 `tree`

- **分类**：树形组件
- **说明**：树形数据展示：展开/折叠、默认展开层级、选中高亮、连线与缩进、接口动态数据、空态
- **默认尺寸**：260 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| data | 树数据 | tree-editor | 写前读实例 |  | 逐个添加节点：填名称 → 添加子节点 → 继续往下加 |
| defaultExpandLevel | 默认展开层级 | number | 可直写 |  | 0 = 全部折叠；99 = 全部展开 |
| disabled | 只读 | toggle | 可直写 |  |  |
| openNewTab | 新窗口打开链接 | toggle | 可直写 |  | 节点链接默认的打开方式：开 = 新窗口打开；节点自己声明了打开方式时以节点为准（仅对配了链接的节点生效） |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiLabelField | 标签字段名 | text | 可直写 |  | 接口返回里「节点显示名」的字段名；留空回落默认别名 |
| apiValueField | 值字段名 | text | 可直写 |  | 节点业务主键字段名；留空用 rec.value |
| apiChildrenField | 子节点字段名 | text | 可直写 |  | 子节点数组字段名；留空回落默认别名 |
| apiLeafField | 叶子判定字段名 | text | 可直写 |  | 声明节点是否为叶子的字段名；留空用 rec.isLeaf |
| lazyUrl | 子节点接口地址 | text | 可直写 |  | 开启懒加载：展开节点时才按此地址拉它的子层。支持占位符 {key}=节点键路径、{value}=节点值、{label}=节点标签，自动 URL 编码；留空则整棵树一次性取完 |
| lazyMethod | 请求方法 | select | 可直写 |  |  |
| lazyHeaders | 请求头 | map-editor | 写前读实例 |  | 逐行填写请求头名与值，无需手写 JSON；留空则不附加额外请求头 |
| virtual | 虚拟滚动 | toggle | 可直写 |  | 开启后只渲染可视窗口内的行，上万个节点也不卡；行高将固定，且节点连接线不可用（窗口化按独立行渲染，画不出跨行连续线） |
| virtualRowHeight | 行高 | number | 可直写 |  | 虚拟滚动必须固定行高才能算位置；改动会影响所有行的位置 |
| overscan | 缓冲行数 | number | 可直写 |  | 视口上下各多渲染几行，快速滚动不易白屏；越大越吃性能 |
| showIcon | 显示展开箭头 | toggle | 可直写 |  |  |
| nodeIconSize | 图标尺寸 | number | 可直写 |  | 节点数据里配了图标时生效（px） |
| showLine | 显示连接线 | toggle | 可直写 |  |  |
| lineColor | 连接线颜色 | color | 可直写 |  |  |
| indent | 缩进 | number | 可直写 |  | 每一级相对父级的水平缩进（px） |
| gap | 节点间距 | number | 可直写 |  |  |
| rowHeight | 行高 | number | 可直写 |  | 0 = 随内容自适应 |
| borderRadius | 节点圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| activeColor | 选中文字色 | color | 可直写 |  |  |
| activeBgColor | 选中背景色 | color | 可直写 |  | 留空则按选中文字色自动生成 |
| hoverBgColor | 悬停背景色 | color | 可直写 |  |  |
| iconColor | 展开箭头颜色 | color | 可直写 |  |  |
| leafIconColor | 叶子节点颜色 | color | 可直写 |  |  |
| emptyText | 空数据提示 | text | 可直写 |  |  |

**默认配置**：较长（1368 字符），见 companion JSON 的 `components.<type>.defaultConfig`。

#### 复选框树 `tree-checkbox`

- **分类**：树形组件
- **说明**：树形多选：复选框勾选、父子级联、半选态、默认勾选、展开层级、接口动态数据
- **默认尺寸**：260 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| data | 树数据 | tree-editor | 写前读实例 |  | 逐个添加节点：填名称 → 添加子节点 → 继续往下加 |
| defaultExpandLevel | 默认展开层级 | number | 可直写 |  | 0 = 全部折叠；99 = 全部展开 |
| defaultCheckedKeys | 默认勾选（键路径） | text | 可直写 |  |  |
| disabled | 只读 | toggle | 可直写 |  |  |
| openNewTab | 新窗口打开链接 | toggle | 可直写 |  | 节点链接默认的打开方式：开 = 新窗口打开；节点自己声明了打开方式时以节点为准（仅对配了链接的节点生效） |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiLabelField | 标签字段名 | text | 可直写 |  | 接口返回里「节点显示名」的字段名；留空回落默认别名 |
| apiValueField | 值字段名 | text | 可直写 |  | 节点业务主键字段名；留空用 rec.value |
| apiChildrenField | 子节点字段名 | text | 可直写 |  | 子节点数组字段名；留空回落默认别名 |
| apiLeafField | 叶子判定字段名 | text | 可直写 |  | 声明节点是否为叶子的字段名；留空用 rec.isLeaf |
| lazyUrl | 子节点接口地址 | text | 可直写 |  | 开启懒加载：展开节点时才按此地址拉它的子层。支持占位符 {key}=节点键路径、{value}=节点值、{label}=节点标签，自动 URL 编码；留空则整棵树一次性取完 |
| lazyMethod | 请求方法 | select | 可直写 |  |  |
| lazyHeaders | 请求头 | map-editor | 写前读实例 |  | 逐行填写请求头名与值，无需手写 JSON；留空则不附加额外请求头 |
| virtual | 虚拟滚动 | toggle | 可直写 |  | 开启后只渲染可视窗口内的行，上万个节点也不卡；行高将固定，且节点连接线不可用（窗口化按独立行渲染，画不出跨行连续线） |
| virtualRowHeight | 行高 | number | 可直写 |  | 虚拟滚动必须固定行高才能算位置；改动会影响所有行的位置 |
| overscan | 缓冲行数 | number | 可直写 |  | 视口上下各多渲染几行，快速滚动不易白屏；越大越吃性能 |
| showIcon | 显示展开箭头 | toggle | 可直写 |  |  |
| nodeIconSize | 图标尺寸 | number | 可直写 |  | 节点数据里配了图标时生效（px） |
| showLine | 显示连接线 | toggle | 可直写 |  |  |
| lineColor | 连接线颜色 | color | 可直写 |  |  |
| indent | 缩进 | number | 可直写 |  | 每一级相对父级的水平缩进（px） |
| gap | 节点间距 | number | 可直写 |  |  |
| rowHeight | 行高 | number | 可直写 |  | 0 = 随内容自适应 |
| borderRadius | 节点圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| activeColor | 选中/勾选色 | color | 可直写 |  |  |
| activeBgColor | 选中背景色 | color | 可直写 |  | 留空则按选中文字色自动生成 |
| hoverBgColor | 悬停背景色 | color | 可直写 |  |  |
| iconColor | 展开箭头颜色 | color | 可直写 |  |  |
| leafIconColor | 叶子节点颜色 | color | 可直写 |  |  |
| checkSize | 复选框尺寸 | number | 可直写 |  |  |
| checkBorder | 复选框边框色 | color | 可直写 |  |  |
| checkIndeterminate | 半选对勾色 | color | 可直写 | "#2196F3" |  |
| halfBg | 半选行底色 | color | 可直写 | "rgba(33,150,243,0.09)" |  |
| emptyText | 空数据提示 | text | 可直写 |  |  |

**默认配置**：较长（1491 字符），见 companion JSON 的 `components.<type>.defaultConfig`。

#### 搜索树 `tree-search`

- **分类**：树形组件
- **说明**：可搜索的树：内置搜索框、实时过滤、命中高亮、自动展开到命中、无匹配提示
- **默认尺寸**：260 × 300
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| data | 树数据 | tree-editor | 写前读实例 |  | 逐个添加节点：填名称 → 添加子节点 → 继续往下加 |
| defaultExpandLevel | 默认展开层级 | number | 可直写 |  | 0 = 全部折叠；99 = 全部展开；搜索时自动展开到命中项 |
| disabled | 只读 | toggle | 可直写 |  |  |
| openNewTab | 新窗口打开链接 | toggle | 可直写 |  | 节点链接默认的打开方式：开 = 新窗口打开；节点自己声明了打开方式时以节点为准（仅对配了链接的节点生效） |
| searchPlaceholder | 搜索框占位文案 | text | 可直写 |  |  |
| noMatchText | 无匹配提示 | text | 可直写 |  | 搜索无结果时显示的文案 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiLabelField | 标签字段名 | text | 可直写 |  | 接口返回里「节点显示名」的字段名；留空回落默认别名 |
| apiValueField | 值字段名 | text | 可直写 |  | 节点业务主键字段名；留空用 rec.value |
| apiChildrenField | 子节点字段名 | text | 可直写 |  | 子节点数组字段名；留空回落默认别名 |
| apiLeafField | 叶子判定字段名 | text | 可直写 |  | 声明节点是否为叶子的字段名；留空用 rec.isLeaf |
| lazyUrl | 子节点接口地址 | text | 可直写 |  | 开启懒加载：展开节点时才按此地址拉它的子层。支持占位符 {key}=节点键路径、{value}=节点值、{label}=节点标签，自动 URL 编码；留空则整棵树一次性取完 |
| lazyMethod | 请求方法 | select | 可直写 |  |  |
| lazyHeaders | 请求头 | map-editor | 写前读实例 |  | 逐行填写请求头名与值，无需手写 JSON；留空则不附加额外请求头 |
| showIcon | 显示展开箭头 | toggle | 可直写 |  |  |
| nodeIconSize | 图标尺寸 | number | 可直写 |  | 节点数据里配了图标时生效（px） |
| showLine | 显示连接线 | toggle | 可直写 |  |  |
| lineColor | 连接线颜色 | color | 可直写 |  |  |
| indent | 缩进 | number | 可直写 |  | 每一级相对父级的水平缩进（px），可设到 2px 等极紧值 |
| gap | 节点间距 | number | 可直写 |  |  |
| rowHeight | 行高 | number | 可直写 |  | 0 = 随内容自适应 |
| borderRadius | 节点圆角 | number | 可直写 |  |  |
| fontSize | 字号 | number | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| activeColor | 选中文字色 | color | 可直写 |  |  |
| activeBgColor | 选中背景色 | color | 可直写 |  | 留空则按选中文字色自动生成 |
| hoverBgColor | 悬停背景色 | color | 可直写 |  |  |
| iconColor | 展开箭头颜色 | color | 可直写 |  |  |
| leafIconColor | 叶子节点颜色 | color | 可直写 |  |  |
| hitColor | 命中高亮色 | color | 可直写 |  |  |
| emptyText | 空数据提示 | text | 可直写 |  |  |

**默认配置**：较长（1368 字符），见 companion JSON 的 `components.<type>.defaultConfig`。

#### 树形表格 `tree-table`

- **分类**：树形组件
- **说明**：树结构 + 多列数据：可展开的树列 + 任意业务字段列（大小/类型/时间等），列宽、对齐、排序可配，可开复选框级联多选；默认开启虚拟滚动，万级节点不卡
- **默认尺寸**：520 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| data | 树数据 | tree-editor | 写前读实例 |  | 逐个添加节点：填名称 → 添加子节点 → 继续往下加 |
| firstColumnHeader | 树列标题 | text | 可直写 |  |  |
| showHeader | 显示表头 | toggle | 可直写 |  |  |
| defaultExpandLevel | 默认展开层级 | number | 可直写 |  | 0 = 全部折叠；99 = 全部展开 |
| showCheckbox | 显示复选框 | toggle | 可直写 |  | 开启后行首显示复选框：勾父铺满全部后代、取消清空全部后代，部分勾选父节点显示半选 |
| defaultCheckedKeys | 默认勾选（键路径） | text | 可直写 |  |  |
| disabled | 只读 | toggle | 可直写 |  |  |
| openNewTab | 新窗口打开链接 | toggle | 可直写 |  | 节点链接默认的打开方式：开 = 新窗口打开；节点自己声明了打开方式时以节点为准（仅对配了链接的节点生效） |
| searchable | 内置搜索 | toggle | 可直写 |  | 开启后表格顶部显示搜索框：输入关键字实时过滤节点，命中项自动展开并高亮 |
| searchPlaceholder | 搜索框占位文案 | text | 可直写 |  |  |
| noMatchText | 无匹配提示 | text | 可直写 |  |  |
| apiColumns | 从接口识别列 | tree-api-columns-picker | 勿凭空造 |  | 获取接口返回数据自动识别树业务字段列：勾选 = 显示该列；下拉 = 单元格渲染形态（链接/图片/状态）。结果写入下方「数据列」（可在其中继续微调列标题/宽度/对齐） |
| columns | 数据列 | list-editor | 写前读实例 |  | 树列右侧的业务字段列：字段名对应节点数据里的键，列标题可另起名；树结构字段（label/children）不作为数据列 |
| ↳ field | 字段名 | text | 可直写 |  | 对应节点数据里的键名：可手打，也可从下拉选（候选=树数据里的字段；点选自动带出类型） |
| ↳ header | 列标题 | text | 可直写 |  |  |
| ↳ width | 列宽 | text | 可直写 |  |  |
| ↳ type | 数据类型 | select | 可直写 | "text" | 决定排序比较口径与格式化/富渲染方式（链接/图片/状态将于后续版本渲染为链接/缩略图/徽标） |
| ↳ format | 格式化 | text | 可直写 |  | 仅对「数字 / 日期」生效：日期按 YYYY-MM-DD HH:mm:ss 重排；数字填整数 N=保留 N 位小数，percent=乘100加% |
| ↳ align | 对齐 | select | 可直写 | "left" |  |
| ↳ sortable | 可排序 | toggle | 可直写 | true | 开启后点击表头排序：升序 → 降序 → 取消；只重排同级行，不影响展开/选中状态 |
| ↳ visible | 显示 | toggle | 可直写 | true |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiLabelField | 标签字段名 | text | 可直写 |  | 接口返回里「节点显示名」的字段名；留空回落默认别名 |
| apiValueField | 值字段名 | text | 可直写 |  | 节点业务主键字段名；留空用 rec.value |
| apiChildrenField | 子节点字段名 | text | 可直写 |  | 子节点数组字段名；留空回落默认别名 |
| apiLeafField | 叶子判定字段名 | text | 可直写 |  | 声明节点是否为叶子的字段名；留空用 rec.isLeaf |
| lazyUrl | 子节点接口地址 | text | 可直写 |  | 开启懒加载：展开节点时才按此地址拉它的子层。支持占位符 {key}=节点键路径、{value}=节点值、{label}=节点标签，自动 URL 编码；留空则整棵树一次性取完 |
| lazyMethod | 请求方法 | select | 可直写 |  |  |
| lazyHeaders | 请求头 | map-editor | 写前读实例 |  | 逐行填写请求头名与值，无需手写 JSON；留空则不附加额外请求头 |
| virtual | 虚拟滚动 | toggle | 可直写 |  | 开启后只渲染可视窗口内的行，上万个节点也不卡；行高将固定，且节点连接线不可用（窗口化按独立行渲染，画不出跨行连续线） |
| virtualRowHeight | 行高 | number | 可直写 |  | 虚拟滚动必须固定行高才能算位置；改动会影响所有行的位置 |
| overscan | 缓冲行数 | number | 可直写 |  | 视口上下各多渲染几行，快速滚动不易白屏；越大越吃性能 |
| showIcon | 显示展开箭头 | toggle | 可直写 |  |  |
| nodeIconSize | 图标尺寸 | number | 可直写 |  | 节点数据里配了图标时生效（px） |
| showLine | 显示连接线 | toggle | 可直写 |  |  |
| treeLineColor | 连接线颜色 | color | 可直写 |  |  |
| indent | 缩进 | number | 可直写 |  | 每一级相对父级的水平缩进（px），可设到 2px 等极紧值 |
| lineColor | 行分隔线颜色 | color | 可直写 |  |  |
| loadingColor | 加载中文字色 | color | 可直写 |  |  |
| errorColor | 加载失败文字色 | color | 可直写 |  |  |
| loadingText | 加载中文案 | text | 可直写 | "加载中…" | 懒加载子节点请求期间的行内提示 |
| errorText | 加载失败文案 | text | 可直写 | "加载失败，点击重试" | 请求失败时的行内提示（点击该行可重试） |
| fontSize | 字号 | number | 可直写 |  |  |
| checkSize | 复选框尺寸 | number | 可直写 |  |  |
| checkBorder | 复选框边框色 | color | 可直写 |  |  |
| checkIndeterminate | 半选对勾色 | color | 可直写 | "#2196F3" |  |
| halfBg | 半选行底色 | color | 可直写 | "rgba(33,150,243,0.09)" |  |
| headerBgColor | 表头背景色 | color | 可直写 |  | 表头常驻顶部，横向滚动时行内容从表头底下过，需不透明底色 |
| headerHeight | 表头高度 | number | 可直写 |  | 0 = 随内容自适应 |
| stripeEnabled | 斑马纹 | toggle | 可直写 |  | 奇数行铺底色，行多时更易逐行读数 |
| stripeColor | 斑马纹颜色 | color | 可直写 |  |  |
| rowHoverEnabled | 行悬浮高亮 | toggle | 可直写 |  |  |
| freezeTreeColumn | 冻结树列 | toggle | 可直写 |  | 横向滚动多列时，第一列（树/层级）固定在左侧不随滚动消失；需配下方底色才能不透明（高亮行自动跟随选中/斑马色） |
| bodyBgColor | 列底色 | color | 可直写 |  | 冻结列的基础底色：不透明时横向滚动的内容不会从树列底下透出，建议与页面背景一致；选中/半选/斑马行自动用各自底色 |
| showToolbar | 展开/折叠工具条 | toggle | 可直写 |  | 开启后表格顶部显示「展开全部 / 折叠全部」两个按钮 |
| wrapBorderEnabled | 显示外框 | toggle | 可直写 |  |  |
| wrapBorderColor | 外框颜色 | color | 可直写 |  |  |
| wrapBorderWidth | 外框宽度 | number | 可直写 |  |  |
| wrapBorderStyle | 外框线型 | select | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| activeColor | 选中文字色 | color | 可直写 |  |  |
| activeBgColor | 选中背景色 | color | 可直写 |  | 留空则按选中文字色自动生成 |
| hoverBgColor | 悬停背景色 | color | 可直写 |  |  |
| iconColor | 表头/箭头颜色 | color | 可直写 |  |  |
| leafIconColor | 叶子节点颜色 | color | 可直写 |  |  |
| emptyText | 空数据提示 | text | 可直写 |  |  |

**默认配置**：较长（2043 字符），见 companion JSON 的 `components.<type>.defaultConfig`。

#### 树形选择器 `tree-select`

- **分类**：树形组件
- **说明**：树形选择：单选/多选、路径回溯显示层级、内置搜索、可清空、失效键自动过滤
- **默认尺寸**：260 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| data | 树数据 | tree-editor | 写前读实例 |  | 逐个添加节点：填名称 → 添加子节点 → 继续往下加 |
| defaultValue | 默认选中（键路径） | text | 可直写 |  | 逗号分隔；数据里已不存在的键会自动过滤 |
| placeholder | 占位文案 | text | 可直写 |  |  |
| defaultExpandLevel | 默认展开层级 | number | 可直写 |  |  |
| disabled | 只读 | toggle | 可直写 |  |  |
| multiple | 多选 | toggle | 可直写 |  | 开 = 可选多个，浮层底部带「确定（已选 N 项）」 |
| checkboxMode | 复选框选择 | toggle | 可直写 |  | 多选时行首显示复选框：勾父铺满全部后代、取消清空全部后代，父节点部分勾选显示半选；选中值只取叶子节点 |
| showPath | 显示层级路径 | toggle | 可直写 |  | 开 = 触发器显示「根 / 子 / 孙」，便于确认选中的深层节点 |
| searchable | 内置搜索 | toggle | 可直写 |  |  |
| clearable | 可清空 | toggle | 可直写 |  | 有值时显示 ✕ 清空按钮 |
| fieldName | 字段名 | text | 可直写 |  | 提交到表单容器的字段名；留空则回落组件标签或“tree-select” |
| separator | 多选连接符 | text | 可直写 |  | 多个选中值的拼接字符（默认英文逗号），单选取单个值不受影响 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiLabelField | 标签字段名 | text | 可直写 |  | 接口返回里「节点显示名」的字段名；留空回落默认别名 |
| apiValueField | 值字段名 | text | 可直写 |  | 节点业务主键字段名；留空用 rec.value |
| apiChildrenField | 子节点字段名 | text | 可直写 |  | 子节点数组字段名；留空回落默认别名 |
| apiLeafField | 叶子判定字段名 | text | 可直写 |  | 声明节点是否为叶子的字段名；留空用 rec.isLeaf |
| lazyUrl | 子节点接口地址 | text | 可直写 |  | 开启懒加载：展开节点时才按此地址拉它的子层。支持占位符 {key}=节点键路径、{value}=节点值、{label}=节点标签，自动 URL 编码；留空则整棵树一次性取完 |
| lazyMethod | 请求方法 | select | 可直写 |  |  |
| lazyHeaders | 请求头 | map-editor | 写前读实例 |  | 逐行填写请求头名与值，无需手写 JSON；留空则不附加额外请求头 |
| virtual | 虚拟滚动 | toggle | 可直写 |  | 开启后只渲染可视窗口内的行，上万个节点也不卡；行高将固定，且节点连接线不可用（窗口化按独立行渲染，画不出跨行连续线） |
| virtualRowHeight | 行高 | number | 可直写 |  | 虚拟滚动必须固定行高才能算位置；改动会影响所有行的位置 |
| overscan | 缓冲行数 | number | 可直写 |  | 视口上下各多渲染几行，快速滚动不易白屏；越大越吃性能 |
| triggerHeight | 触发器高度 | number | 可直写 |  |  |
| panelBg | 浮层背景色 | color | 可直写 |  |  |
| panelBorder | 浮层边框色 | color | 可直写 |  |  |
| panelMaxH | 浮层最大高度 | number | 可直写 |  |  |
| selectSearchPlaceholder | 搜索框占位 | text | 可直写 |  |  |
| showIcon | 显示展开箭头 | toggle | 可直写 |  |  |
| nodeIconSize | 图标尺寸 | number | 可直写 |  | 节点数据里配了图标时生效（px） |
| showLine | 显示连接线 | toggle | 可直写 |  |  |
| treeLineColor | 连接线颜色 | color | 可直写 |  |  |
| indent | 缩进 | number | 可直写 |  | 每一级相对父级的水平缩进（px），可设到 2px 等极紧值 |
| fontSize | 字号 | number | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| activeColor | 选中文字色 | color | 可直写 |  |  |
| activeBgColor | 选中背景色 | color | 可直写 |  | 留空则按选中文字色自动生成 |
| hoverBgColor | 悬停背景色 | color | 可直写 |  |  |
| iconColor | 箭头/图标颜色 | color | 可直写 |  |  |
| leafIconColor | 叶子节点颜色 | color | 可直写 |  |  |
| hitBg | 搜索命中底色 | color | 可直写 |  |  |
| emptyText | 空数据提示 | text | 可直写 |  |  |

**默认配置**：较长（1630 字符），见 companion JSON 的 `components.<type>.defaultConfig`。

### 分类：ccat_icon（3）

#### 图标 `icon`

- **分类**：图标组件
- **说明**：单个图标：六种图标来源、尺寸/配色/底色/圆角/边框/阴影/透明度、旋转翻转与持续旋转、悬浮放大、可挂链接、可绑定接口动态图标
- **默认尺寸**：64 × 64
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| icon | 图标 | icon-picker | 照抄实例 |  | 支持 Material 图标、自定义图标库、图片 URL、Emoji、文字图元 |
| size | 图标尺寸 | number | 可直写 |  | 自然尺寸；开启「随拖动框等比缩放」时会按框大小整体缩放 |
| label | 说明文字 | text | 可直写 |  | 留空则只显示图标 |
| layout | 图标文字排布 | select | 可直写 |  |  |
| gap | 图标与文字间距 | number | 可直写 |  |  |
| labelSize | 文字字号 | number | 可直写 |  |  |
| labelColor | 文字颜色 | color | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| color | 图标颜色 | color | 可直写 |  | 留空跟随文字色（currentColor） |
| bgColor | 背景色 | color | 可直写 |  |  |
| padding | 内边距 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  | 面板值为倍数，实际像素 = 值 × 主题圆角基数（与表单/媒体组件同口径） |
| borderWidth | 边框宽度 | number | 可直写 |  |  |
| borderStyle | 边框线型 | select | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| shadow | 投影 | toggle | 可直写 |  |  |
| opacity | 不透明度 | number | 可直写 |  |  |
| rotate | 旋转角度 | number | 可直写 |  |  |
| flipH | 水平翻转 | toggle | 可直写 |  |  |
| flipV | 垂直翻转 | toggle | 可直写 |  |  |
| spin | 持续旋转 | toggle | 可直写 |  | 常用于加载/刷新类图标 |
| spinDuration | 旋转周期(秒) | number | 可直写 |  |  |
| hoverScale | 悬浮放大倍数 | number | 可直写 |  |  |
| hoverDuration | 过渡时长(秒) | number | 可直写 |  |  |
| href | 跳转链接 | text | 可直写 |  |  |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| align | 水平对齐 | select | 可直写 |  |  |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  | 开：图标按拖动框尺寸整体等比缩放并居中；关：保持自然尺寸 |

**默认配置（defaultConfig）**

```json
{"icon":"material:widgets","size":32,"label":"","href":"","linkTarget":"_blank","color":"","bgColor":"transparent","padding":0,"borderRadius":0,"borderWidth":0,"borderColor":"rgba(255,255,255,0.2)","borderStyle":"solid","shadow":false,"opacity":1,"rotate":0,"flipH":false,"flipV":false,"spin":false,"spinDuration":2,"hoverScale":1,"hoverDuration":0.25,"scaleFit":true,"align":"center","layout":"horizontal","gap":8,"labelSize":13,"labelColor":"rgba(255,255,255,0.85)"}
```

#### 图标列表 `icon-list`

- **分类**：图标组件
- **说明**：图标 + 文字的条目列表：横向/纵向排布、多列、条目底色与悬浮态、图标配色，支持接口动态条目与认证联动
- **默认尺寸**：320 × 80
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| items | 条目 | list-editor | 写前读实例 |  | 逐条添加：选图标 → 填文字 → （可选）填提交值 |
| ↳ icon | 图标 | icon-picker | 照抄实例 | "material:star" |  |
| ↳ label | 文字 | text | 可直写 |  |  |
| ↳ value | 提交值（可空） | text | 可直写 |  |  |
| layout | 排布方向 | select | 可直写 |  |  |
| columns | 列数（仅横向） | number | 可直写 |  | 0 = 自动排列不换行 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| iconSize | 图标尺寸 | number | 可直写 |  |  |
| iconColor | 图标颜色 | color | 可直写 |  | 留空跟随文字色 |
| labelSize | 文字字号 | number | 可直写 |  |  |
| labelColor | 文字颜色 | color | 可直写 |  |  |
| gap | 条目间距 | number | 可直写 |  |  |
| itemPadding | 条目内边距 | number | 可直写 |  |  |
| itemBgColor | 条目背景色 | color | 可直写 |  |  |
| itemRadius | 条目圆角 | number | 可直写 |  |  |
| itemBorderWidth | 条目边框宽度 | number | 可直写 |  |  |
| itemBorderColor | 条目边框颜色 | color | 可直写 |  |  |
| hoverBgColor | 条目悬浮背景色 | color | 可直写 |  |  |
| align | 水平对齐 | select | 可直写 |  |  |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"items":"dashboard|总览\nbar_chart|统计\nsettings|设置","layout":"horizontal","columns":0,"iconSize":20,"iconColor":"","labelSize":13,"labelColor":"rgba(255,255,255,0.85)","gap":16,"itemPadding":6,"itemBgColor":"transparent","itemRadius":0,"itemBorderWidth":0,"itemBorderColor":"rgba(255,255,255,0.12)","hoverBgColor":"rgba(255,255,255,0.08)","align":"left","scaleFit":true}
```

#### 图标按钮 `icon-button`

- **分类**：图标组件
- **说明**：带图标（可含文字）的按钮：实心/描边/文字三种形态、尺寸档位、配色、投影、禁用与链接、接口动态图标
- **默认尺寸**：120 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| icon | 图标 | icon-picker | 照抄实例 |  |  |
| text | 按钮文字 | text | 可直写 |  | 留空则为纯图标按钮 |
| variant | 形态 | select | 可直写 |  |  |
| size | 尺寸 | select | 可直写 |  |  |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| staticData | 静态数据 | json-data | 写前读实例 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| color | 主题色 | color | 可直写 |  |  |
| textColor | 按钮文字色 | color | 可直写 |  | 留空时：实心形态白字、描边/文字形态跟随主题色 |
| iconColor | 图标颜色 | color | 可直写 |  | 留空跟随按钮文字色 |
| hoverBgColor | 悬浮背景色 | color | 可直写 |  | 留空则按形态自动派生 |
| opacity | 不透明度 | number | 可直写 |  |  |
| fontSize | 文字字号 | number | 可直写 |  |  |
| paddingX | 左右内边距 | number | 可直写 |  |  |
| gap | 图标与文字间距 | number | 可直写 |  |  |
| borderRadius | 圆角 | number | 可直写 |  |  |
| borderWidth | 边框宽度 | number | 可直写 |  | 仅「描边」形态生效 |
| shadow | 投影 | toggle | 可直写 |  |  |
| hoverScale | 悬浮放大倍数 | number | 可直写 |  |  |
| hoverDuration | 过渡时长(秒) | number | 可直写 |  |  |
| disabled | 禁用 | toggle | 可直写 |  |  |
| href | 跳转链接 | text | 可直写 |  |  |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| align | 水平对齐 | select | 可直写 |  |  |
| scaleFit | 随拖动框等比缩放 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"icon":"material:add","text":"新建","variant":"solid","size":"medium","color":"#2196F3","textColor":"","iconColor":"","fontSize":13,"paddingX":16,"gap":6,"borderRadius":4,"borderWidth":1,"shadow":false,"opacity":1,"hoverBgColor":"","hoverScale":1,"hoverDuration":0.25,"disabled":false,"href":"","linkTarget":"_blank","scaleFit":true,"align":"left"}
```

### 分类：ccat_auth（8）

#### 登录表单 `auth-login-form`

- **分类**：认证组件
- **说明**：支持 Session / JWT / Basic Auth 三种模式，每个元素可独立配置样式
- **默认尺寸**：380 × 420
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| authPreset | 认证预设 | select | 可直写 |  | 选择匹配你后端的预设，所有配置自动填充，只需填入 API 地址即可使用。自定义预设可在下方保存 |
| authMode | 认证模式 | select | 可直写 |  | JWT 最通用；OAuth2 用于 accessToken/refreshToken 风格；Session 依赖 Cookie；Basic 适合简单 API |
| apiUrl | 登录 API 地址 | text | 可直写 |  | 登录接口的完整 URL 或相对路径 |
| method | 请求方法 | select | 可直写 |  | 绝大多数登录接口用 POST |
| savePresetName | 预设名称 | text | 可直写 |  | 将当前配置保存为自定义预设，下次可直接选择 |
| _savePresetAction | 保存为自定义预设 | action | 非数据 |  | 将当前所有认证配置保存为自定义预设，保存后可在上方下拉中复用 |
| showAdvanced | 展开高级选项 | toggle | 可直写 |  | 自定义预设/手动配置端点/映射/Token 存储等 |
| endpoints | API 端点列表 | list-editor | 写前读实例 |  |  |
| ↳ id | ID | text | 可直写 | "" |  |
| ↳ name | 名称 | text | 可直写 | "" |  |
| ↳ path | 路径 | text | 可直写 | "" |  |
| ↳ method | 方法 | select | 可直写 | "POST" |  |
| ↳ endpointType | 类型 | select | 可直写 | "login" |  |
| ↳ contentType | 请求体类型 | select | 可直写 | "" | 按端点配置请求体的编码方式。默认 JSON；后端期望表单可直接选“表单”，不必改代码 |
| mappingTemplate | 映射模板 | select | 可直写 |  | 选择匹配后端响应结构的模板，自动生成字段映射。不确定选哪个？登录后系统会自动探测字段名 |
| responseMappings | 字段映射 | list-editor | 写前读实例 |  |  |
| ↳ sourcePath | 响应路径 | text | 可直写 | "" |  |
| ↳ targetKey | 缓存键 | text | 可直写 | "" |  |
| ↳ saveToCache | 存缓存 | toggle | 可直写 | true |  |
| ↳ isExpirationTime | 过期时间 | toggle | 可直写 | false |  |
| tokenField | Token 字段路径 | text | 可直写 |  | 从登录响应中提取 token 的路径。留空时自动探测 |
| refreshTokenField | RefreshToken 字段 | text | 可直写 |  | 留空时自动探测 |
| expiresInField | 过期时间字段 | text | 可直写 |  | 留空时自动探测 |
| userField | User 字段路径 | text | 可直写 |  | 留空时自动探测 |
| codeField | 业务码字段路径 | text | 可直写 |  | 很多后端业务失败也返回 HTTP 200，错误提示放在业务码+信息字段里。填写业务码所在路径后，命中即可判定成败；留空则 HTTP 200 即成功（兼容返回纯数据的后端） |
| successCodes | 成功业务码 | text | 可直写 |  | 逗号分隔的数字，业务码命中即为成功。默认 0,200 |
| msgField | 错误信息字段路径 | text | 可直写 |  | 业务失败时从哪个字段取错误提示 |
| msgFallback | 兜底错误文案 | text | 可直写 |  | 错误信息字段为空时的默认提示 |
| tokenStorage | 存储方式 | select | 可直写 |  |  |
| tokenKey | Token 键名 | text | 可直写 |  | 存储到 localStorage/sessionStorage 的键名，一般不需改 |
| tokenHeader | Header 名称 | text | 可直写 |  | 注入请求头的名称，如 Authorization / X-Auth-Token |
| tokenPrefix | Token 前缀 | text | 可直写 |  | Token 前缀，如 Bearer / Basic / 空 |
| refreshEnabled | 启用自动刷新 | toggle | 可直写 |  | Token 过期前自动刷新，避免用户重新登录 |
| refreshThreshold | 提前刷新秒数 | slider | 可直写 |  | Token 过期前多少秒触发刷新，建议 30-60 秒 |
| refreshEndpointPath | 刷新端点路径 | text | 可直写 |  | 刷新 Token 的 API 路径，选预设后自动填充 |
| refreshEndpointMethod | 刷新请求方法 | select | 可直写 |  | POST 把 refreshToken 放在请求体；GET 放在 URL 参数 |
| headerConfigs | 自定义 Header 列表 | list-editor | 写前读实例 |  |  |
| ↳ headerName | Header 名称 | text | 可直写 | "" |  |
| ↳ valueTemplate | 值模板 | text | 可直写 | "" |  |
| useDynamicParams | 启用动态参数模式 | toggle | 可直写 |  | 启用后从 authParams 列表动态渲染表单输入框，彻底替代硬编码的用户名/密码/租户等字段。每个参数可配置 key/label/位置(body/query/formData)/必填/是否密码 |
| authParams | 认证参数列表 | list-editor | 写前读实例 |  |  |
| ↳ id | ID | text | 可直写 | "" |  |
| ↳ key | 参数名 | text | 可直写 | "" |  |
| ↳ label | 标签 | text | 可直写 | "" |  |
| ↳ location | 位置 | select | 可直写 | "body" |  |
| ↳ required | 必填 | toggle | 可直写 | false |  |
| ↳ isSecret | 密码 | toggle | 可直写 | false |  |
| initiallyHidden | 初始隐藏 | toggle | 可直写 |  | 启用后表单初始不可见，需由 auth-guard 唤起时才显示 |
| containerBgColor | 背景色 | color | 可直写 |  |  |
| containerBorderColor | 边框颜色 | color | 可直写 |  |  |
| containerBorderRadius | 圆角 | slider | 可直写 |  |  |
| containerPadding | 内边距 | slider | 可直写 |  |  |
| fieldGap | 字段间距 | slider | 可直写 |  |  |
| containerShadow | 阴影 | select | 可直写 |  |  |
| showTitle | 显示标题 | toggle | 可直写 |  |  |
| titleText | 标题文字 | text | 可直写 |  |  |
| titleFontSize | 字体大小 | slider | 可直写 |  |  |
| titleColor | 文字颜色 | color | 可直写 |  |  |
| titleFontWeight | 字重 | select | 可直写 |  |  |
| titleAlign | 对齐 | select | 可直写 |  |  |
| titleMarginBottom | 下边距 | slider | 可直写 |  |  |
| showSubtitle | 显示副标题 | toggle | 可直写 |  |  |
| subtitleText | 副标题文字 | text | 可直写 |  |  |
| subtitleFontSize | 字体大小 | slider | 可直写 |  |  |
| subtitleColor | 文字颜色 | color | 可直写 |  |  |
| subtitleAlign | 对齐 | select | 可直写 |  |  |
| usernameLabel | 标签文字 | text | 可直写 |  |  |
| usernamePlaceholder | 占位提示 | text | 可直写 |  |  |
| usernameBgColor | 背景色 | color | 可直写 |  |  |
| usernameTextColor | 文字颜色 | color | 可直写 |  |  |
| usernameBorderColor | 边框颜色 | color | 可直写 |  |  |
| usernameFocusColor | 聚焦边框色 | color | 可直写 |  |  |
| usernameBorderRadius | 圆角 | slider | 可直写 |  |  |
| usernameHeight | 高度 | slider | 可直写 |  |  |
| usernameFontSize | 字体大小 | slider | 可直写 |  |  |
| usernameLabelColor | 标签颜色 | color | 可直写 |  |  |
| passwordLabel | 标签文字 | text | 可直写 |  |  |
| passwordPlaceholder | 占位提示 | text | 可直写 |  |  |
| passwordBgColor | 背景色 | color | 可直写 |  |  |
| passwordTextColor | 文字颜色 | color | 可直写 |  |  |
| passwordBorderColor | 边框颜色 | color | 可直写 |  |  |
| passwordFocusColor | 聚焦边框色 | color | 可直写 |  |  |
| passwordBorderRadius | 圆角 | slider | 可直写 |  |  |
| passwordHeight | 高度 | slider | 可直写 |  |  |
| passwordFontSize | 字体大小 | slider | 可直写 |  |  |
| passwordLabelColor | 标签颜色 | color | 可直写 |  |  |
| passwordShowToggle | 显示/隐藏密码切换 | toggle | 可直写 |  |  |
| buttonText | 按钮文字 | text | 可直写 |  |  |
| buttonBgColor | 背景色 | color | 可直写 |  |  |
| buttonTextColor | 文字颜色 | color | 可直写 |  |  |
| buttonHoverColor | 悬停背景色 | color | 可直写 |  |  |
| buttonFontSize | 字体大小 | slider | 可直写 |  |  |
| buttonBorderRadius | 圆角 | slider | 可直写 |  |  |
| buttonHeight | 高度 | slider | 可直写 |  |  |
| buttonFullWidth | 撑满宽度 | toggle | 可直写 |  |  |
| showRemember | 显示记住我 | toggle | 可直写 |  |  |
| rememberLabel | 标签文字 | text | 可直写 |  |  |
| rememberFontSize | 字体大小 | slider | 可直写 |  |  |
| rememberColor | 文字颜色 | color | 可直写 |  |  |
| rememberAccentColor | 勾选色 | color | 可直写 |  |  |
| showForgot | 显示忘记密码 | toggle | 可直写 |  |  |
| forgotText | 链接文字 | text | 可直写 |  |  |
| forgotUrl | 链接地址 | text | 可直写 |  |  |
| forgotLinkColor | 链接颜色 | color | 可直写 |  |  |
| forgotFontSize | 字体大小 | slider | 可直写 |  |  |
| errorBgColor | 背景色 | color | 可直写 |  |  |
| errorTextColor | 文字颜色 | color | 可直写 |  |  |
| errorBorderRadius | 圆角 | slider | 可直写 |  |  |
| showTenantField | 显示租户输入框 | toggle | 可直写 |  | 多租户系统使用，租户值通过 Header 注入请求 |
| tenantLabel | 标签文字 | text | 可直写 |  |  |
| tenantPlaceholder | 占位提示 | text | 可直写 |  |  |
| tenantRequired | 必填 | toggle | 可直写 |  |  |
| tenantHeaderName | Header 名称 | text | 可直写 |  | 租户值注入的请求头名称 |
| tenantDefaultValue | 默认值 | text | 可直写 |  | 预设的租户ID，用户不填时使用此值 |
| tenantBgColor | 背景色 | color | 可直写 |  |  |
| tenantTextColor | 文字颜色 | color | 可直写 |  |  |
| tenantBorderColor | 边框颜色 | color | 可直写 |  |  |
| tenantFocusColor | 聚焦边框色 | color | 可直写 |  |  |
| tenantBorderRadius | 圆角 | slider | 可直写 |  |  |
| tenantHeight | 高度 | slider | 可直写 |  |  |
| tenantFontSize | 字体大小 | slider | 可直写 |  |  |
| tenantLabelColor | 标签颜色 | color | 可直写 |  |  |
| showCaptcha | 显示验证码 | toggle | 可直写 |  | 图形验证码、滑块验证码或点选验证码 |
| captchaType | 验证码类型 | select | 可直写 |  |  |
| captchaLabel | 标签文字 | text | 可直写 |  |  |
| captchaPlaceholder | 占位提示 | text | 可直写 |  |  |
| captchaEndpoint | 验证码图片 API | text | 可直写 |  | 获取验证码图片的接口地址，返回图片或 base64 |
| captchaWidth | 图片宽度 | slider | 可直写 |  |  |
| captchaHeight | 图片高度 | slider | 可直写 |  |  |
| captchaBgColor | 输入框背景色 | color | 可直写 |  |  |
| captchaTextColor | 输入框文字色 | color | 可直写 |  |  |
| captchaBorderColor | 输入框边框色 | color | 可直写 |  |  |
| captchaBorderRadius | 圆角 | slider | 可直写 |  |  |
| captchaFontSize | 字体大小 | slider | 可直写 |  |  |
| captchaRefreshColor | 刷新按钮色 | color | 可直写 |  |  |
| loginType | 登录方式 | select | 可直写 |  | 选择「两者都支持」会在表单顶部显示切换 Tab |
| smsLabel | 手机号标签 | text | 可直写 |  |  |
| smsPlaceholder | 手机号占位提示 | text | 可直写 |  |  |
| smsCodeLabel | 验证码标签 | text | 可直写 |  |  |
| smsCodePlaceholder | 验证码占位提示 | text | 可直写 |  |  |
| smsCodeLength | 验证码长度 | slider | 可直写 |  |  |
| smsButtonText | 发送按钮文字 | text | 可直写 |  |  |
| smsEndpoint | 发送验证码 API | text | 可直写 |  | 发送短信验证码的接口地址 |
| smsCooldown | 冷却秒数 | slider | 可直写 |  | 发送后倒计时秒数 |
| smsBgColor | 手机号背景色 | color | 可直写 |  |  |
| smsTextColor | 手机号文字色 | color | 可直写 |  |  |
| smsBorderColor | 手机号边框色 | color | 可直写 |  |  |
| smsBorderRadius | 手机号圆角 | slider | 可直写 |  |  |
| smsHeight | 手机号高度 | slider | 可直写 |  |  |
| smsFontSize | 手机号字体 | slider | 可直写 |  |  |
| smsLabelColor | 手机号标签色 | color | 可直写 |  |  |
| smsCodeBgColor | 验证码背景色 | color | 可直写 |  |  |
| smsCodeTextColor | 验证码文字色 | color | 可直写 |  |  |
| smsCodeBorderColor | 验证码边框色 | color | 可直写 |  |  |
| smsCodeBorderRadius | 验证码圆角 | slider | 可直写 |  |  |
| smsCodeHeight | 验证码高度 | slider | 可直写 |  |  |
| smsCodeFontSize | 验证码字体 | slider | 可直写 |  |  |
| smsCodeLabelColor | 验证码标签色 | color | 可直写 |  |  |
| smsButtonBgColor | 发送按钮背景色 | color | 可直写 |  |  |
| smsButtonTextColor | 发送按钮文字色 | color | 可直写 |  |  |
| smsButtonFontSize | 发送按钮字体 | slider | 可直写 |  |  |
| smsButtonBorderRadius | 发送按钮圆角 | slider | 可直写 |  |  |
| smsButtonHoverColor | 发送按钮悬停色 | color | 可直写 |  |  |
| showSocialLogin | 显示社交登录 | toggle | 可直写 |  | 显示第三方登录按钮（微信/GitHub/Google 等） |
| socialLoginTitle | 标题文字 | text | 可直写 |  |  |
| socialLoginTitleColor | 标题颜色 | color | 可直写 |  |  |
| socialLoginTitleFontSize | 标题字体 | slider | 可直写 |  |  |
| socialLoginGap | 按钮间距 | slider | 可直写 |  |  |
| socialLoginBgColor | 按钮背景色 | color | 可直写 |  | 自定义社交按钮的默认背景色（可被单独覆盖） |
| socialLoginBorderRadius | 按钮圆角 | slider | 可直写 |  |  |
| socialLoginSize | 按钮大小 | slider | 可直写 |  |  |
| socialLoginLayout | 布局方式 | select | 可直写 |  |  |
| socialButtons | 社交按钮列表 | list-editor | 写前读实例 |  |  |
| ↳ id | ID | text | 可直写 | "" |  |
| ↳ label | 标签 | text | 可直写 | "" |  |
| ↳ icon | 图标 | select | 可直写 | "github" |  |
| ↳ authUrl | OAuth 地址 | text | 可直写 | "" |  |
| ↳ bgColor | 背景色 | text | 可直写 | "#333333" |  |
| ↳ textColor | 文字色 | text | 可直写 | "#ffffff" |  |

**默认配置**：较长（4698 字符），见 companion JSON 的 `components.<type>.defaultConfig`。

#### 路由守卫 `auth-guard`

- **分类**：认证组件
- **说明**：未登录时显示登录入口，已登录时渲染子内容
- **默认尺寸**：400 × 300
- **能力**：resizable/draggable/embeddable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| fallbackText | 提示文字 | text | 可直写 |  |  |
| showLoginButton | 显示登录按钮 | toggle | 可直写 |  |  |
| fallbackButtonText | 按钮文字 | text | 可直写 |  |  |
| loginRedirectUrl | 登录页地址 | text | 可直写 |  |  |
| onUnauthenticatedAction | 未认证时动作 | select | 可直写 |  | 选择「唤起登录表单」时，未认证会 dispatch CustomEvent 到指定 login-form 组件 |
| loginFormId | 登录表单组件 | select | 可直写 |  | 目标 login-form 的组件 ID，留空则广播事件 |
| autoRedirect | 未认证自动跳转 | toggle | 可直写 |  | 启用后，未认证时自动跳转到指定 URL（覆盖 fallback 显示） |
| autoRedirectUrl | 跳转地址 | text | 可直写 |  |  |
| checkTokenExpiry | 检查 token 过期 | toggle | 可直写 |  | 启用后，JWT 模式下检查 token 过期时间，过期时尝试 refresh |
| syncWithLoginForm | 与登录组件同步配置 | toggle | 可直写 | true | 开启时自动跟随登录表单的 Token 存储方式与键名 |
| tokenKey | Token 键名 | text | 可直写 |  | 必须与登录组件的 Token 键名一致 |
| tokenStorage | 存储方式 | select | 可直写 |  | 内存模式仅限单页应用，多页面站点请用 localStorage/sessionStorage |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| buttonBgColor | 按钮背景色 | color | 可直写 |  |  |
| buttonTextColor | 按钮文字色 | color | 可直写 |  |  |
| borderRadius | 圆角 | slider | 可直写 |  |  |
| fontSize | 字体大小 | slider | 可直写 |  |  |
| hideWhenAuthenticated | 已认证时隐藏守卫 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"fallbackText":"请先登录后查看内容","fallbackButtonText":"去登录","loginRedirectUrl":"/login","showLoginButton":true,"hideWhenAuthenticated":true,"onUnauthenticatedAction":"none","loginFormId":"","autoRedirect":false,"autoRedirectUrl":"/login","checkTokenExpiry":true,"syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage","bgColor":"#f5f5f5","textColor":"#666666","buttonBgColor":"#1976d2","buttonTextColor":"#ffffff","borderRadius":8,"fontSize":14}
```

#### 用户信息 `auth-user-profile`

- **分类**：认证组件
- **说明**：展示当前登录用户的头像、名称、角色等信息
- **默认尺寸**：220 × 50
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| showAvatar | 显示头像 | toggle | 可直写 |  |  |
| showName | 显示名称 | toggle | 可直写 |  |  |
| showRole | 显示角色 | toggle | 可直写 |  |  |
| showEmail | 显示邮箱 | toggle | 可直写 |  |  |
| layout | 布局方向 | select | 可直写 |  |  |
| nameField | 名称字段 | text | 可直写 |  |  |
| avatarField | 头像字段 | text | 可直写 |  |  |
| roleField | 角色字段 | text | 可直写 |  |  |
| emailField | 邮箱字段 | text | 可直写 |  |  |
| userDisplayConfig | 展示字段映射 | list-editor | 写前读实例 |  | 多条 displayType 为「头像」的配置，仅第一条生效 |
| ↳ cacheKey | 存储键名 | text | 可直写 | "" |  |
| ↳ objectPath | 对象路径 | text | 可直写 | "" |  |
| ↳ displayType | 展示类型 | select | 可直写 | "name" |  |
| ↳ customLabel | 自定义标签 | text | 可直写 | "" |  |
| syncWithLoginForm | 与登录组件同步配置 | toggle | 可直写 | true | 开启时自动跟随登录表单的 Token 存储方式与键名 |
| tokenKey | Token 键名 | text | 可直写 |  | 必须与登录组件的 Token 键名一致，用于读取缓存的用户数据 |
| tokenStorage | 存储方式 | select | 可直写 |  | 内存模式仅限单页应用，多页面站点请用 localStorage/sessionStorage |
| avatarSize | 头像大小 | slider | 可直写 |  |  |
| fontSize | 字体大小 | slider | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| avatarBgColor | 头像底色 | color | 可直写 |  |  |
| placeholderName | 占位名称 | text | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"showAvatar":true,"showName":true,"showRole":false,"showEmail":false,"avatarSize":40,"fontSize":14,"nameField":"name","avatarField":"avatar","roleField":"role","emailField":"email","bgColor":"transparent","textColor":"#333333","avatarBgColor":"#1976d2","layout":"horizontal","placeholderName":"未登录","userDisplayConfig":[],"syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage"}
```

#### 退出登录 `auth-logout-button`

- **分类**：认证组件
- **说明**：清除认证状态并跳转，可选调用后端 logout API
- **默认尺寸**：120 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 按钮文字 | text | 可直写 |  |  |
| redirectUrl | 跳转地址 | text | 可直写 |  |  |
| variant | 样式 | select | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字色 | color | 可直写 |  |  |
| fontSize | 字体大小 | slider | 可直写 |  |  |
| borderRadius | 圆角 | slider | 可直写 |  |  |
| confirmBeforeLogout | 退出前确认 | toggle | 可直写 |  |  |
| confirmText | 确认提示 | text | 可直写 |  |  |
| callLogoutApi | 调用后端退出 API | toggle | 可直写 |  |  |
| logoutApiUrl | 退出 API 地址 | text | 可直写 |  |  |
| logoutMethod | 退出 API 方法 | select | 可直写 |  |  |
| syncWithLoginForm | 与登录组件同步配置 | toggle | 可直写 | true | 开启时自动跟随登录表单的 Token 存储方式与键名 |
| tokenKey | Token 键名 | text | 可直写 |  | 必须与登录组件的 Token 键名一致，否则退出时无法清除正确的 token |
| tokenStorage | 存储方式 | select | 可直写 |  | 内存模式仅限单页应用，多页面站点请用 localStorage/sessionStorage |

**默认配置（defaultConfig）**

```json
{"text":"退出登录","redirectUrl":"/login","variant":"contained","bgColor":"#f44336","textColor":"#ffffff","fontSize":14,"borderRadius":4,"confirmBeforeLogout":false,"confirmText":"确定要退出登录吗？","callLogoutApi":false,"logoutApiUrl":"","logoutMethod":"POST","syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage"}
```

#### OAuth 登录 `auth-oauth-button`

- **分类**：认证组件
- **说明**：OAuth 2.0 授权码模式登录按钮，支持 PKCE
- **默认尺寸**：200 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 按钮文字 | text | 可直写 |  |  |
| authUrl | 授权 URL | text | 可直写 |  |  |
| clientId | Client ID | text | 可直写 |  |  |
| clientSecret | Client Secret | text | 可直写 |  | PKCE 模式无需填写；标准授权码模式用于后端换 token |
| redirectUri | 回调地址 | text | 可直写 |  |  |
| scope | Scope | text | 可直写 |  |  |
| usePKCE | 启用 PKCE | toggle | 可直写 |  |  |
| tokenEndpoint | Token 端点 | text | 可直写 |  | 用授权码换 access_token 的 API 地址 |
| userInfoEndpoint | 用户信息端点 | text | 可直写 |  | 获取用户信息的 API 地址（可选） |
| tokenField | Token 字段路径 | text | 可直写 |  | token 端点响应中凭证字段的路径，支持点号嵌套，如 data.access_token |
| refreshTokenField | 刷新令牌字段 | text | 可直写 |  | token 端点响应中刷新令牌字段的路径 |
| expiresInField | 过期秒数字段 | text | 可直写 |  | token 端点响应中过期时间（秒）字段的路径 |
| syncWithLoginForm | 与登录组件同步配置 | toggle | 可直写 | true | 开启时自动跟随登录表单的 Token 存储方式与键名 |
| tokenKey | Token 键名 | text | 可直写 |  | 必须与登录组件的 Token 键名一致 |
| tokenStorage | 存储方式 | select | 可直写 |  | 内存模式仅限单页应用，多页面站点请用 localStorage/sessionStorage |
| variant | 样式 | select | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字色 | color | 可直写 |  |  |
| fontSize | 字体大小 | slider | 可直写 |  |  |
| borderRadius | 圆角 | slider | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"text":"使用第三方登录","authUrl":"","clientId":"","clientSecret":"","redirectUri":"","scope":"openid profile email","usePKCE":false,"tokenEndpoint":"","userInfoEndpoint":"","tokenField":"access_token","refreshTokenField":"refresh_token","expiresInField":"expires_in","syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage","variant":"outlined","bgColor":"#1976d2","textColor":"#ffffff","fontSize":14,"borderRadius":4}
```

#### 注册表单 `auth-register-form`

- **分类**：认证组件
- **说明**：用户自助注册表单，字段完全可配置，注册成功后可自动登录并联动认证体系
- **默认尺寸**：360 × 380
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| apiUrl | API 地址 | text | 可直写 |  |  |
| method | 请求方法 | select | 可直写 |  |  |
| title | 标题 | text | 可直写 |  |  |
| buttonText | 按钮文字 | text | 可直写 |  |  |
| fields | 表单字段 | list-editor | 写前读实例 |  |  |
| ↳ name | 字段名 | text | 可直写 | "" | 提交到 API 的键名 |
| ↳ label | 标签 | text | 可直写 | "" |  |
| ↳ type | 类型 | select | 可直写 | "text" |  |
| ↳ required | 必填 | toggle | 可直写 | false |  |
| ↳ placeholder | 占位提示 | text | 可直写 | "" |  |
| ↳ minLength | 最小长度 | text | 可直写 | "0" | 0 表示不限制 |
| ↳ showToggle | 密码可见切换 | toggle | 可直写 | false | 仅密码类型有效 |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字颜色 | color | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderRadius | 圆角 | slider | 可直写 |  |  |
| fontSize | 字体大小 | slider | 可直写 |  |  |
| successText | 成功提示 | text | 可直写 |  |  |
| redirectUrl | 跳转地址 | text | 可直写 |  |  |
| autoLoginAfterRegister | 注册后自动登录 | toggle | 可直写 |  | 开启后从注册响应提取 token 并写入认证状态 |
| autoLoginMode | 自动登录模式 | select | 可直写 |  | 注册后写入 __deskcraft_auth_mode 缓存键，AuthGuard 据此识别认证模式 |
| tokenField | Token 字段名 | text | 可直写 |  |  |
| refreshTokenField | RefreshToken 字段名 | text | 可直写 |  |  |
| expiresInField | ExpiresIn 字段名 | text | 可直写 |  |  |
| userField | User 字段名 | text | 可直写 |  |  |
| syncWithLoginForm | 与登录组件同步配置 | toggle | 可直写 | true | 开启时自动跟随登录表单的 Token 存储方式与键名 |
| tokenKey | Token 存储键名 | text | 可直写 |  | 必须与登录组件的 Token 键名一致 |
| tokenStorage | 存储方式 | select | 可直写 |  | 内存模式仅限单页应用，多页面站点请用 localStorage/sessionStorage |
| buttonBgColor | 按钮背景色 | color | 可直写 |  |  |
| buttonTextColor | 按钮文字色 | color | 可直写 |  |  |
| redirectDelay | 跳转延迟(ms) | slider | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"apiUrl":"","method":"POST","title":"注册","buttonText":"注册","bgColor":"#ffffff","textColor":"#333333","borderColor":"#e0e0e0","borderRadius":8,"fontSize":14,"fields":[{"name":"username","label":"用户名","type":"text","required":true,"placeholder":"请输入用户名","minLength":"3","group":"UI 样式"},{"name":"password","label":"密码","type":"password","required":true,"placeholder":"请输入密码","minLength":"6","showToggle":true,"group":"UI 样式"},{"name":"confirmPassword","label":"确认密码","type":"password","required":true,"placeholder":"请再次输入密码","minLength":"0","showToggle":true,"group":"UI 样式"},{"name":"email","label":"邮箱","type":"email","required":false,"placeholder":"请输入邮箱","minLength":"0","group":"UI 样式"}],"buttonBgColor":"#1976d2","buttonTextColor":"#ffffff","tokenField":"token","refreshTokenField":"refreshToken","expiresInField":"expiresIn","userField":"user","autoLoginAfterRegister":false,"syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage","successText":"注册成功","redirectUrl":"/login","redirectDelay":1500}
```

#### SSO 登录 `auth-sso-button`

- **分类**：认证组件
- **说明**：SSO 单点登录按钮，支持 CAS / SAML / OIDC 协议，含完整回调处理链
- **默认尺寸**：200 × 40
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| text | 按钮文字 | text | 可直写 |  |  |
| ssoUrl | SSO 授权地址 | text | 可直写 |  |  |
| protocol | 协议 | select | 可直写 |  |  |
| redirectUri | 回调地址 | text | 可直写 |  |  |
| tokenEndpoint | Token 端点 | text | 可直写 |  | 用授权码/token 换 access_token 的 API 地址 |
| userInfoEndpoint | 用户信息端点 | text | 可直写 |  | 获取用户信息的 API 地址（可选） |
| tokenField | 响应 Token 字段 | text | 可直写 |  | Token 端点响应中凭证字段的路径，支持点号嵌套，如 data.access_token |
| refreshTokenField | 刷新令牌字段 | text | 可直写 |  | Token 端点响应中刷新令牌字段的路径 |
| expiresInField | 过期秒数字段 | text | 可直写 |  | Token 端点响应中过期时间（秒）字段的路径 |
| userField | 响应 User 字段 | text | 可直写 |  | 用户信息响应中用户对象的字段名 |
| syncWithLoginForm | 与登录组件同步配置 | toggle | 可直写 | true | 开启时自动跟随登录表单的 Token 存储方式与键名 |
| tokenKey | 存储键名 | text | 可直写 |  | 必须与登录组件的 Token 键名一致 |
| tokenStorage | 存储方式 | select | 可直写 |  | 内存模式仅限单页应用，多页面站点请用 localStorage/sessionStorage |
| redirectOnSuccess | 成功跳转地址 | text | 可直写 |  | 留空则不跳转 |
| redirectDelay | 跳转延迟(ms) | slider | 可直写 |  |  |
| variant | 样式 | select | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字色 | color | 可直写 |  |  |
| borderColor | 边框色 | color | 可直写 |  |  |
| fontSize | 字体大小 | slider | 可直写 |  |  |
| borderRadius | 圆角 | slider | 可直写 |  |  |
| fullWidth | 撑满宽度 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"text":"SSO 登录","ssoUrl":"","protocol":"oidc","tokenEndpoint":"","userInfoEndpoint":"","redirectUri":"","syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage","tokenField":"access_token","refreshTokenField":"refresh_token","expiresInField":"expires_in","userField":"user","redirectOnSuccess":"","redirectDelay":1500,"variant":"outlined","bgColor":"#1976d2","textColor":"#ffffff","borderColor":"#1976d2","fontSize":14,"borderRadius":4,"fullWidth":true}
```

#### API Key 配置 `auth-api-key-config`

- **分类**：认证组件
- **说明**：API Key 输入组件，支持 header / query 两种注入方式，保存后联动认证体系
- **默认尺寸**：300 × 44
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| headerName | Header 名称 | text | 可直写 |  |  |
| position | 注入位置 | select | 可直写 |  |  |
| placeholder | 输入框占位文字 | text | 可直写 |  |  |
| buttonText | 按钮文字 | text | 可直写 |  |  |
| syncWithLoginForm | 与登录组件同步配置 | toggle | 可直写 | true | 开启时自动跟随登录表单的 Token 存储方式与键名 |
| tokenKey | 存储键名 | text | 可直写 |  | 必须与登录组件的 Token 键名一致 |
| tokenStorage | 存储方式 | select | 可直写 |  | 内存模式仅限单页应用，多页面站点请用 localStorage/sessionStorage |
| redirectOnSuccess | 成功跳转地址 | text | 可直写 |  | 留空则不跳转 |
| redirectDelay | 跳转延迟(ms) | slider | 可直写 |  |  |
| variant | 按钮样式 | select | 可直写 |  |  |
| bgColor | 背景色 | color | 可直写 |  |  |
| textColor | 文字色 | color | 可直写 |  |  |
| borderColor | 边框色 | color | 可直写 |  |  |
| buttonBgColor | 按钮背景色 | color | 可直写 |  |  |
| buttonTextColor | 按钮文字色 | color | 可直写 |  |  |
| fontSize | 字体大小 | slider | 可直写 |  |  |
| borderRadius | 圆角 | slider | 可直写 |  |  |
| fullWidth | 撑满宽度 | toggle | 可直写 |  |  |
| showPasswordToggle | 密码可见切换 | toggle | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"headerName":"X-API-Key","position":"header","placeholder":"输入 API Key","buttonText":"保存","syncWithLoginForm":true,"tokenKey":"auth_token","tokenStorage":"localStorage","redirectOnSuccess":"","redirectDelay":1500,"bgColor":"#ffffff","textColor":"#333333","borderColor":"#d0d0d8","buttonBgColor":"#1976d2","buttonTextColor":"#ffffff","variant":"contained","fontSize":14,"borderRadius":8,"fullWidth":true,"showPasswordToggle":true}
```

### 分类：ccat_embed（1）

#### 网页嵌入 `iframe`

- **分类**：外部嵌入
- **说明**：网页嵌入组件：嵌入外部网页/表单/地图/在线视频，支持全屏、沙箱策略、懒加载与接口动态地址
- **默认尺寸**：480 × 320
- **能力**：resizable/draggable

**可配置属性（configSchema）**

| key | 标签 | 类型 | 档位 | 默认 | 说明 |
| --- | --- | --- | --- | --- | --- |
| src | 嵌入地址 | text | 可直写 |  | 支持完整地址/相对路径；接口模式下由数据源提供 |
| title | 无障碍标题 | text | 可直写 |  | 读屏软件朗读的嵌入内容说明；留空回退「嵌入式内容」 |
| ariaLabel | ARIA 标签 | text | 可直写 |  | 辅助技术（读屏软件）朗读的精确标签；留空回退「无障碍标题」 |
| caption | 题注 | text | 可直写 |  | 叠在嵌入内容底部的说明文字 |
| emptyText | 空态提示 | text | 可直写 |  | 未设置嵌入地址时显示 |
| link | 跳转链接 | text | 可直写 |  | 填写后 iframe 组件整体变为可点击链接 |
| linkTarget | 打开方式 | select | 可直写 |  |  |
| allowFullscreen | 允许全屏 | toggle | 可直写 |  | 嵌入内容可进入全屏（在线视频/地图/PPT 等需要） |
| loading | 加载方式 | select | 可直写 |  | 懒加载减少首屏负担；需要立即生效的嵌入（如问卷统计）选立即加载 |
| sandbox | 沙箱策略 | select | 可直写 |  | 限制嵌入内容的权限等级：🔓 开放=无限制（仅信任网站），🔒 锁定=仅脚本+同源，⚠️ 交互=额外开放表单和弹窗 |
| allow | 功能权限 | text | 可直写 |  | 透传 Feature Policy：允许嵌入页使用的能力（分号分隔）；留空不加限制 |
| autoHeight | 自适应高度 | toggle | 可直写 |  | 开启后嵌入页按内容实际高度自动撑开，不再裁切在画布固定高度内。同源场景自动测量内容高度；跨域场景需内容页向父页发送 postMessage({ type: 'auto-height', height }) 回传。编辑画布内不生效（编辑态沙箱收窄，无法读取同源文档高度），预览态与发布端生效 |
| responsiveScale | 响应式缩放 | toggle | 可直写 |  | 开启后容器级 transform:scale() 按画布实际宽度自适应缩放嵌入内容，防止固定宽度嵌入页在窄容器内出现横向滚动条。打印态自动关闭以保正文清晰 |
| loadTimeoutSec | 加载超时 | number | 可直写 |  | 秒数；超过该时长仍未加载完成则显示「加载超时」提示（跨域嵌入没有可用的失败事件，定时器是唯一可靠兜底）。0 = 关闭，保持一直显示加载中 |
| referrerPolicy | 来源标识 | select | 可直写 |  | 嵌入请求携带的来源信息；涉及隐私或防盗链时可选不发送 |
| dataSourceId | 全局数据源 | global-datasource | 勿凭空造 |  | 绑定后本组件数据来自该全局数据源，忽略下方自带静态/接口配置 |
| dataMode | 数据模式 | select | 可直写 |  |  |
| apiUrl | API 地址 | text | 可直写 |  | 完整地址直连；相对路径自动拼接全局 baseUrl |
| apiPath | 接口路径 | text | 可直写 |  | 与全局 baseUrl 拼接；填写完整 API 地址时可留空 |
| apiMethod | 请求方式 | select | 可直写 |  |  |
| apiDataPath | 数据路径 | text | 可直写 |  | 从接口响应取值，支持点路径 |
| apiHeaders | 请求头 | map-editor | 写前读实例 |  |  |
| apiBody | 请求体 | map-editor | 写前读实例 |  |  |
| apiInterval | 轮询间隔(秒) | number | 可直写 |  | 0 表示仅加载一次，大于 0 则周期性刷新 |
| authEnabled | 认证注入 | select | 可直写 | null | 跟随站点全局：站点开启认证就带 Token，否则不带；强制注入：即使站点全局关闭也带上；不注入：公开接口，明确不带 |
| apiSrcField | 嵌入地址字段 | text | 可直写 |  | 从响应中取嵌入地址的字段（支持 data.x.y 点路径）；留空依次尝试 url → src → iframe → embed → path |
| borderRadius | 圆角 | number | 可直写 |  | 面板值 × 主题圆角基数（10）——与表单/媒体族全组同一口径 |
| bgColor | 背景色 | color | 可直写 |  | 嵌入内容未铺满时露出的底色 |
| borderWidth | 边框粗细 | number | 可直写 |  |  |
| borderColor | 边框颜色 | color | 可直写 |  |  |
| borderStyle | 边框样式 | select | 可直写 |  |  |
| boxShadow | 阴影 | text | 可直写 |  | 完整 CSS box-shadow 值；留空无阴影 |
| opacity | 不透明度 | number | 可直写 |  |  |
| hoverScale | 悬浮放大倍数 | number | 可直写 |  | 1 表示不放大；1.05 表示指针悬浮时放大 5% |
| hoverDuration | 悬浮动画时长 | number | 可直写 |  | 秒 |
| captionFontSize | 题注字号 | number | 可直写 |  |  |
| captionColor | 题注文字色 | color | 可直写 |  |  |
| captionBg | 题注背景 | text | 可直写 |  | 任意 CSS background 值（支持渐变）；留空为纯色兜底 |
| emptyBg | 空态底色 | color | 可直写 |  |  |
| emptyColor | 空态文字色 | color | 可直写 |  |  |

**默认配置（defaultConfig）**

```json
{"src":"","title":"","ariaLabel":"","caption":"","emptyText":"未设置嵌入地址","link":"","linkTarget":"_self","allowFullscreen":false,"loading":"lazy","referrerPolicy":"no-referrer-when-downgrade","sandbox":"","allow":"","autoHeight":false,"loadTimeoutSec":0,"dataSourceId":"","dataMode":"static","apiUrl":"","apiMethod":"GET","apiInterval":0,"apiDataPath":"","authEnabled":false,"apiSrcField":"","bgColor":"transparent","borderWidth":0,"borderColor":"#d0d0d8","borderStyle":"solid","borderRadius":0,"boxShadow":"","opacity":1,"hoverScale":1,"hoverDuration":0.3,"captionColor":"rgba(255,255,255,0.92)","captionBg":"linear-gradient(transparent, rgba(0,0,0,0.62))","captionFontSize":13,"emptyBg":"","emptyColor":"","responsiveScale":false}
```

---
*本说明书由 `src/editor/apiSpec.ts` 从组件注册表实时生成，与运行期编辑器口径一致。*