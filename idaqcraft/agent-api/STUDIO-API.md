# 智能数采边缘网关 · 空间大屏设计器全量能力说明书

specVersion: 1.0.0 · digest: fnv1a-6099dcc4

## 数据模型

- **SceneDSL**：设计器场景真源（scenes 表）：id/name/description/coordinateSystem/camera/bounds/layers/bindings/variables/layout/globalComponents/views/activeViewId/editorComponents/editorLayers/canvasConfig/categoryId/tags/thumbnail/status/publishedAt/metadata/createdAt/updatedAt。
- **SceneView**：视图：id/name/icon/components/layers/canvasConfig/viewport/eventBindings/devicePlacements；activeViewId 指向当前编辑视图。
- **SceneComponent**：组件实例：id/type/name/transform/rotation/scale/config/zIndex/visible/locked/parentId；type 必须是 SCREEN_COMPONENT_CATALOG 的 type。
- **SceneLayer**：空间图层：id/name/type/dimension/source/visible/zIndex/opacity/minZoom/maxZoom/style/metadata。
- **DataBinding**：组件数据绑定：id/sourceId/field/targetProperty/transform/type；sourceId 指向平台侧数据通道/在册 API，不由画面自造连接。
- **EventBinding**：事件绑定：id/sourceComponentId/sourceEvent/targetComponentId/targetAction/params/condition/enabled/throttle。
- **SpatialScreenProfile**：运行画面文件真源 gateway/screens/<id>.json：canvas/layers/components/bindings/datasources/views/runtime/publish；studio_* 的 screen_scenes 只是镜像副本。
- **ComponentPlugin**：组件插件：component_plugins 表行（id/type/name/version/description/icon/category/builtIn/enabled/author + 配置/能力/事件/动作 JSON 列），与界面组件中心同表。
- **MapLibrary**：图库：map_libraries 表行（id/name/description/mapType/sourceFile/sourceFormat/geojsonPath/coordinateSystem/targetCrs/bounds/layers/entityCount/metadata/thumbnail/status/publishedAt/dataDir/groupId/cadbinPath）。
- **MapLibraryGroup**：图库分组：map_library_groups 表行（id/name/description/mapType/parentId/sortOrder/createdAt/updatedAt）。
- **ComponentCategory**：组件分类：component_categories 表行（id/name/icon/color/sortOrder/parentId/description/createdAt/updatedAt）。
- **NodeStatus**：运行态状态快照 {node_id,state,shape,text,latest}；画面从引擎状态读显示节点的产出。

## 组件目录（含 typeNo）

- **text** — 文本 / 基础组件 · typeNo=1
  - 文本组件，支持富文本
  - 配置键：content, fontSize, fontWeight, color, textAlign
- **image** — 图片 / 基础组件 · typeNo=2
  - 图片组件
  - 配置键：source, fit, borderRadius
- **shape** — 形状 / 基础组件 · typeNo=3
  - 基础形状，矩形/圆形/线条
  - 配置键：shapeType, fill, stroke, strokeWidth, borderRadius
- **echart** — ECharts图表 / 图表组件 · typeNo=4
  - ECharts 数据可视化图表
  - 配置键：theme, option
- **metric** — 指标卡 / 图表组件 · typeNo=5
  - 数据指标卡片
  - 配置键：title, value, unit, color
- **map-tile** — 瓦片地图 / 地图组件 · typeNo=6
  - 2D 瓦片地图，支持 OSM/天地图/高德等瓦片服务
  - 配置键：mapLibraryId, tileUrl, crs, center, zoom, minZoom, maxZoom, pitch, bearing, showControls
- **map-cad** — CAD图纸 / 地图组件 · typeNo=7
  - CAD 图纸查看组件，支持 DXF/DWG 格式
  - 配置键：mapLibraryId, fitMode, backgroundColor, backgroundOpacity, lineColor, contentOpacity, showBorder, borderColor, borderWidth
- **map-blueprint** — 图片蓝图 / 地图组件 · typeNo=8
  - 图片蓝图/平面图，支持图片配准叠加到地图
  - 配置键：mapLibraryId, imageUrl, bounds, opacity, showBaseMap, baseMapUrl
- **map-globe** — 三维地球 / 地图组件 · typeNo=9
  - 三维地球组件，支持 3D Tiles、地形、三维模型
  - 配置键：ionAccessToken, terrainEnabled, imageryProvider, center, zoom, pitch
- **map-heatmap** — 热力地图 / 地图组件 · typeNo=10
  - 热力图/数据可视化地图，支持热力、轨迹、聚合等
  - 配置键：baseMapUrl, heatmapRadius, heatmapIntensity, heatmapOpacity
- **video** — 视频 / 媒体组件 · typeNo=11
  - 视频播放组件
  - 配置键：source, autoplay, muted, controls
- **device** — 设备卡片 / 数据组件 · typeNo=12
  - 设备状态卡片，绑定设备后实时显示在线状态与数据（工业专属渲染器后期扩展）
  - 配置键：deviceId, title, showStatus, variant
- (hidden) **value-card** — 数值卡 / 数据组件 · typeNo=13
  - 历史 P1 数值卡，兼容已有 profile
  - 配置键：title, unit, accent
- (hidden) **status** — 状态灯 / 数据组件 · typeNo=14
  - 历史状态灯，兼容已有 profile
  - 配置键：title, onValue
- (hidden) **line** — 趋势图 / 数据组件 · typeNo=15
  - 历史趋势图，兼容已有 profile
  - 配置键：title, unit, accent
- (hidden) **echart-line** — 折线图 / 数据组件 · typeNo=16
  - 历史折线图，兼容已有 profile
  - 配置键：seriesName, accent, categories, values
- (hidden) **echart-bar** — 柱状图 / 数据组件 · typeNo=17
  - 历史柱状图，兼容已有 profile
  - 配置键：seriesName, accent, categories, values
- (hidden) **echart-pie** — 饼图 / 数据组件 · typeNo=18
  - 历史饼图，兼容已有 profile
  - 配置键：data
- (hidden) **echart-gauge** — 仪表盘 / 数据组件 · typeNo=19
  - 历史仪表盘，兼容已有 profile
  - 配置键：label, value, max, accent
- (hidden) **space-map** — 空间底图 / 基础组件 · typeNo=20
  - 历史离线 SVG 空间视图，兼容已有 profile
  - 配置键：title, theme, grid, showGrid, showHeat, points, zones, lines

## 库表与真源

- `scenes 表 / scene_* / scene_patch`：设计器场景真源：组件/视图/图层/事件/绑定/数据源列全在这里。
- `gateway/screens/<id>.json / screen_*`：运行画面文件真源与发布包；profile 文件驱动，桌面壳只编译一次。
- `screen_scenes 表 / studio_*`：文件库镜像副本；冷启动可读，但不是设计器主写面。
- `component_plugins / component_categories 表`：组件中心插件与分类真源；IPC 与 Agent API 共用仓储。
- `map_libraries / map_library_groups 表`：图库与分组真源；IPC 与 Agent API 共用仓储。
- `SCREEN_COMPONENT_CATALOG`：内置组件目录（20 项，含 hidden 读档兼容项），设计器组件中心选型真源。
- `scenes`：设计器场景与 SceneDSL JSON 列的真源；scene_* / scene_patch 读写。（可写）
- `screen_scenes`：gateway/screens 文件库的镜像副本；studio_* 读写副本，不改设计器。（可写）
- `screen_categories`：大屏分类镜像副本；studio_category_* 读写。（可写）
- `component_categories`：组件分类真源；studio_component_category_* 读写。（可写）
- `component_plugins`：组件插件真源；studio_plugin_* 读写，界面 IPC 同表。（可写）
- `map_libraries`：图库真源；studio_map_library_* 读写，界面 IPC 同表。（可写）
- `map_library_groups`：图库分组真源；studio_map_group_* 读写。（可写）
- `data_sources`：参考项目遗留空表；当前不开放 CRUD，数据源由平台侧流程/通道定义。（只读/空表）
- `auth_config / user_settings`：遗留空表；compat 默认响应，不接 Agent API。（只读/空表）

## IPC 命令

`scene_list` · `scene_create` · `scene_read` · `scene_rename` · `scene_duplicate` · `scene_delete` · `scene_patch` · `screen_scene_list` · `screen_scene_upsert` · `screen_scene_get_by_id` · `screen_scene_delete` · `screen_scene_set_active` · `screen_category_list` · `screen_category_upsert` · `screen_category_delete` · `get_all_component_plugins` · `get_enabled_component_plugins` · `get_component_categories` · `get_component_plugin_by_type` · `create_component_plugin` · `save_component_plugin` · `delete_component_plugin` · `create_component_category` · `save_component_category` · `delete_component_category` · `get_all_map_libraries` · `get_map_libraries_by_type` · `get_published_map_libraries` · `get_published_map_libraries_by_type` · `get_map_library_groups` · `save_map_library` · `create_tile_map_library` · `create_blueprint_map_library` · `delete_map_library` · `publish_map_library` · `unpublish_map_library` · `create_map_library_group` · `update_map_library_group` · `delete_map_library_group`

## 动作面（设计器相关）

- **scene_create** [场景/工程本体] — 冷启动建空白场景：Rust 直写 scenes 表，不依赖编辑器窗口（解决「外部 AI 只能接管已打开场景」这条真缺口）。必填 name，可选 description/categoryId；返回新 id 与落库时间。新场景无视图无组件，下一步 scene_open + view_add / canvas_set。禁进 plan_apply。；sideEffect=write
- **scene_read** [场景/工程本体] — 从SQLite 持久化真源读场景：不带 sceneId 列全部场景摘要；带 sceneId + detail=summary|full 读视图/组件/画布/主题/API/数据源。无需编辑器窗口；编辑器若有未保存改动，以 scene_open 后 overview 为准。禁进 plan_apply。；sideEffect=read
- **scene_rename** [场景/工程本体] — 改 scenes 表里场景名（Rust 直写，与界面重命名共用同一张表）。必填 {sceneId,name}；禁进 plan_apply。；sideEffect=write
- **scene_duplicate** [场景/工程本体] — 整行复制场景（含视图/组件/绑定/API/数据源），生成新 id 与新时间戳；工作目录绑定不自动继承，需另行 workdir_bind。必填 sceneId，可选新 name。禁进 plan_apply。；sideEffect=write
- **scene_delete** [场景/工程本体] — 删除 scenes 表一行（DB 级不可逆，必须 confirm=true；磁盘工程目录不动，项目目录删除仍在用户按钮/废纸篓链上）。禁进 plan_apply。；sideEffect=write
- **screen_list** [空间大屏] — 列出绑定工程目录 gateway/screens/index.json 中的全部大屏。只读；黑盒成品下 AI 据此发现可编辑的屏幕。；sideEffect=read
- **screen_get** [空间大屏] — 回读 gateway/screens/<id>.json 完整 profile（画布/图层/组件/绑定/数据源/运行与发布参数）。改屏前必须先回读，禁止凭记忆下笔。；sideEffect=read
- **screen_set** [空间大屏] — 整份写入/新建屏幕 profile，并同步登记 index.json。id 以 screenId 为准；未提供的字段由 normalize 回落默认。host 编排写盘，禁进装配批。；sideEffect=write
- **screen_patch** [空间大屏] — 增量修改屏幕 profile：对象递归合并、数组整体替换，id 不可改写。AI 辅助设计大屏时优先用本动作，避免整份覆盖误伤。；sideEffect=write
- **screen_preview** [空间大屏] — P0 结构化预览：回读 profile 并给画布尺寸与组件/绑定计数。P1 接通用桌面壳像素预览；当前绝不假装已截到真实大屏。；sideEffect=read
- **screen_publish** [空间大屏] — 发布大屏：只生成 dist/screens/<id>/ 配置包、launcher 描述符与 build-history 镜像，绝不调用 cargo tauri build。桌面壳只编译一次。；sideEffect=write
- **studio_overview** [空间大屏设计器] — 冷启动读大屏设计器概览：screen_scenes / screen_categories 计数、激活场景与全部场景摘要。Rust 直读 SQLite，无需打开设计器；可选 workDir 过滤。禁进 plan_apply。；sideEffect=read
- **studio_scene_list** [空间大屏设计器] — 列出大屏场景摘要（id/name/workDir/category/status/isActive/profileBytes），不含完整 profileJson。Rust 直读 screen_scenes 表；要全文用 studio_scene_get。禁进 plan_apply。；sideEffect=read
- **studio_scene_get** [空间大屏设计器] — 按 id 回读大屏场景整行（含 profileJson）并附解析后的 profile 对象；改屏前必须先回读，禁止凭记忆下笔。id 必须是 SPS@<纯数字>。禁进 plan_apply。；sideEffect=read
- **studio_scene_upsert** [空间大屏设计器] — 整行写入/覆盖大屏场景（Rust 直写 screen_scenes，与界面 screen_scene_upsert 同表同列）。必填完整 scene 对象；profileJson 必须是 JSON 对象字符串，id 必须 SPS@<纯数字>。库记录落盘后如需文件镜像另调 screen_set。禁进 plan_apply。；sideEffect=write
- **studio_scene_set_active** [空间大屏设计器] — 设置工程内激活大屏；同 workDir 其余行 isActive 归零。必填 { id, workDir }，落点不替 AI 猜。禁进 plan_apply。；sideEffect=write
- **studio_scene_delete** [空间大屏设计器] — 删除 screen_scenes 中的一行（DB 级不可逆）。必须带 confirm:true 单独调用；不级联文件 profile，也不进 plan_apply。；sideEffect=write
- **studio_category_list** [空间大屏设计器] — 列出 screen_categories 分组（可按 workDir 过滤）。Rust 直读，冷启动可用；禁进 plan_apply。；sideEffect=read
- **studio_category_upsert** [空间大屏设计器] — 写入/覆盖大屏分组（Rust 直写 screen_categories，与界面 screen_category_upsert 同表）。必填完整 category 对象；id/name/workDir 不得为空。禁进 plan_apply。；sideEffect=write
- **scene_patch** [场景编辑] — 冷启动直接改 scenes 表真源：patch 白名单只接受 name/description/status/categoryId 与 layers/bindings/variables/layout/editorComponents/editorLayers/canvasConfig/globalComponents/views/activeViewId/viewportSyncRules/tags/thumbnail/metadata/dataSources/theme/apiConfig；未知键一律拒收。改前必须 scene_read {sceneId,detail:'full'} 回读；视图与 activeViewId 必须自洽；落的是设计器真源，不是 screen_scenes 镜像。禁进 plan_apply。；sideEffect=write
- **studio_category_delete** [空间大屏设计器] — 删除大屏分组（DB 级不可逆，必带 confirm:true；场景行不会自动迁移）。禁进 plan_apply。；sideEffect=write
- **studio_plugin_list** [空间大屏设计器] — 列出组件插件记录（component_plugins）；冷启动无窗口可用。禁进 plan_apply。；sideEffect=read
- **studio_plugin_upsert** [空间大屏设计器] — 写入/覆盖组件插件（v27 component_plugins，与界面 IPC 同表）。禁进 plan_apply。；sideEffect=write
- **studio_plugin_delete** [空间大屏设计器] — 删除组件插件（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。；sideEffect=write
- **studio_component_category_list** [空间大屏设计器] — 列出组件分类（component_categories）。禁进 plan_apply。；sideEffect=read
- **studio_component_category_upsert** [空间大屏设计器] — 写入/覆盖组件分类（component_categories）。禁进 plan_apply。；sideEffect=write
- **studio_component_category_delete** [空间大屏设计器] — 删除组件分类（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。；sideEffect=write
- **studio_map_library_list** [空间大屏设计器] — 列出图库（map_libraries），可选 mapType 过滤。禁进 plan_apply。；sideEffect=read
- **studio_map_library_upsert** [空间大屏设计器] — 写入/覆盖图库记录（map_libraries，与界面 IPC 同表）。禁进 plan_apply。；sideEffect=write
- **studio_map_library_delete** [空间大屏设计器] — 删除图库记录（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。；sideEffect=write
- **studio_map_group_list** [空间大屏设计器] — 列出图库分组（map_library_groups）。禁进 plan_apply。；sideEffect=read
- **studio_map_group_upsert** [空间大屏设计器] — 写入/覆盖图库分组（map_library_groups）。禁进 plan_apply。；sideEffect=write
- **studio_map_group_delete** [空间大屏设计器] — 删除图库分组（DB 级不可逆，必带 confirm:true）。禁进 plan_apply。；sideEffect=write
- **studio_component_catalog** [空间大屏设计器] — 冷启动读大屏组件目录（component-brief.json.screenComponents ← SCREEN_COMPONENT_CATALOG）：type/typeNo/分类/默认尺寸/可配键；大屏 typeNo 是独立命名空间。免开设计器；禁进 plan_apply。；sideEffect=read
- **scene_list** [场景] — 列出发布目标下的场景（项目快照）。；sideEffect=read
- **scene_open** [场景] — 打开一个场景到编辑器。；sideEffect=write
