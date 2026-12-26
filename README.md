# 测试网关

用于测试

## 目录结构

| 目录 | 职责 |
|---|---|
| `gateway/` | 工程清单（gateway.toml）、流程定义（flows.json）、编辑器视图状态配置（editor-config.json）、大屏配置真源（screens/）、Agent API 契约 |
| `backend/` | Rust 基座（守护服务：南向采集 / 北向上报 / HTTP API） |
| `frontend/` | Web 控制台（由网关编辑器画布发布生成，不手工维护） |
| `types/` | 类型包（协议能力插件：解析规则即数据，带版本与隔离） |
| `data/` | SQLite（控制面持久化） |
| `.github/workflows/build.yml` | GitHub Actions 多平台编译（Linux/Windows），push 出产物（版本 TEST-<run号>） |

## 说明

- 本工程由 idaq-craft（网关编辑器）生成与托管；编辑画面在编辑器里做，发布产物落在 `frontend/`。
- `backend/` 是独立可编译的 Rust 守护进程（无 Tauri 依赖）：每个 tab 流程一个独立引擎，可由云端按 flow id 单独管理。
- `gateway/capability-manifest.json` 是发布时生成的能力映射清单（type → typeNo → configSchema）；后端与 AI 都读它，不再两处手抄类型。
- 后端控制面：`GET /flows`、`POST /flows/:id/deploy`、`POST /flows/:id/probe`、`GET /manifest`（详见 `backend/README.md`）。
- 协议能力不是代码而是**类型包**：喂协议文档 → AI 生成解析候选 → 人复核确权 → 固化为包 → 启用生效。
- Agent API 契约见 `idaqcraft/agent-api/`（第三方 AI 助手从这里发现并调用编辑器接口）。
- **发布=产品**：本工程已绑定 GitHub Actions——push 自动编 Linux/Windows 两平台，产物是可下载的产品包（二进制 + config.toml + gateway/ + frontend/dist/ + run.sh/run.bat），解压后跑运行脚本即启动单进程网关（后端+前端+大屏全在内），浏览器访问 `http://<IP>:8084/` 看流程节点运行图。版本只有一个：每次 push 编译出一版，标识 `TEST-<run号>`；需要长期留存就把产物拉到本机 `releases/`。本地交叉编译也可跑 `./build-targets.sh`。

### 流程节点位置的记忆规律（第三方 AI 必读）

- `gateway/flows.json` 里每个节点的 `x` / `y` 是**画布上的布局坐标**，属于用户手动摆放的结果，
  与节点功能、连线关系无关。
- **坐标由编辑器在节点拖动结束时写入并记住**：一次拖动 = 一次位置更新（不进撤销栈，避免历史被碎化），
  同时把流程标记为「已修改」。保存到磁盘后，再次打开工程 / 离开再回到编辑页，节点仍停在用户放的位置。
- 除非用户再次拖动或在属性面板调整，坐标保持不变：外部 AI 读取、导出、发布流程时**不得擅自重排或
  归一化节点坐标**，必须原样保留 `x` / `y`。
- 节点不会被拖出当前可视画布边界；贴边时节点紧贴边框。第三方 AI 生成/修改 flows.json 时建议节点
  落在画布可视范围内，避免节点在编辑器中不可见。
- 画布的**缩放比例与平移位置**（视口）与网格间距等视图状态，统一落在本工程的
  `gateway/editor-config.json`（与 flows.json 同级、随工程走）。这是黑盒成品下第三方 AI 读写
  画布视觉状态的唯一入口：Agent API `config_get` 回读、`config_set` 写入；写后编辑器自动回灌。
  字段：viewports（按容器 id 的 {x,y,zoom}）、grid.gap、ui.minimapVisible（右下角缩略图开关）。
- `editor-config.json` 与编辑器双向同步：人工在编辑器调视图 → 保存时写文件；AI 直接改文件 →
  编辑器 3 秒内回灌。外部 AI 只需认准工作目录的这个文件，不要去猜数据库或源码里的隐藏状态。
- 空间大屏的真源是 `gateway/screens/<id>.json`（清单见 `gateway/screens/index.json`）：画布、图层、
  组件、绑定、数据源、运行与发布参数全在文件里，不放 SQLite。Agent API `screen_list/get/set/patch/
  preview/publish` 可读写；发布只生成配置包与 launcher，桌面壳只编译一次，不给每个屏重编 App。
