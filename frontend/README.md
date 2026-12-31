# frontend — 网关运行时前端（编辑=预览=发布同源）

Rust 网关进程 fallback 直接托管 `dist/`：未命中 http in 端点的请求一律回退 `dist/index.html`（SPA）。
源码按 **FSD（Feature-Sliced Design）** 分层 —— 后端是 DDD 分层，前端是它在界面侧的对应物：按「层 → 切片 → 段(model/ui/api)」切分，
节点家族、流程、分组、画布各自是实体，依赖严格单向，任何一层都能单独替换。

## 目录（分层）

| 路径 | 层 | 作用 |
| --- | --- | --- |
| `src/app/main.tsx` | app | 应用入口：读 `window.__GATEWAY_CONSOLE__` 引导数据 → 挂主题 → 挂载页面 |
| `src/pages/console/ConsolePage.tsx` | pages | 页面：只做编排（拼 widget + 订阅 feature），不碰画布库、不发请求 |
| `src/widgets/console-header/` | widgets | 顶栏（工程名 / tab / 视图画面 / 全屏） |
| `src/widgets/flow-canvas/` | widgets | 流程画布构件：`ui/FlowCanvasPanel.tsx` + `model/useConsoleGraph.ts`（唯一用 `@xyflow/react` 的地方） |
| `src/widgets/inspector-panel/` | widgets | 右侧属性面板（运行态调参 / 只读字段） |
| `src/features/console-tabs/` | features | 顶栏 tab：清单 `consoleTabs.ts` + `useConsoleTabs` |
| `src/features/node-status/` | features | 节点状态轮询（`GET /nodes/status`） |
| `src/features/node-actions/` | features | 节点动作：左侧按钮触发（inject）、右侧按钮查看（debug） |
| `src/features/debug-drawer/` | features | 调试输出弹窗：捕获 `debug` 节点输出（实时/暂停/清空/搜索/范围/展开/复制） |
| `src/features/runtime-tuning/` | features | 运行态调参：`PATCH …/params` + `GET /overrides` |
| `src/entities/node/` | entities | 节点实体：`model/{catalog,icons,sizing,families}` + `ui/{CapabilityNode,PropertyView}` |
| `src/entities/flow/` | entities | 流程实体：网格 `model/grid.ts` |
| `src/entities/group/` | entities | 分组实体：`model/groupLayout.ts`（组框布局） |
| `src/entities/canvas/` | entities | 画布实体：`model/canvasStyle.ts`（底色 / 网格色 / 浮层色调） |
| `src/shared/api/runtimeClient.ts` | shared | HTTP 契约层（**唯一 fetch 点**，对应网关 `/flows` `/nodes` `/manifest`） |
| `src/shared/lib/` | shared | 通用工具（`useNotice` 提示） |
| `src/shared/theme/` | shared | MUI 主题（`buildTheme` / `brand`，与编辑器同一份） |
| `src/shared/types/` | shared | `flow.ts`（流程节点定义）/ `runtime.ts`（NodeStatus 契约）/ `editor.ts`（配置字段等类型子集） |
| `index.html` | — | Vite 开发入口（`npm run dev`） |
| `dist/` | — | 发布产物：`index.html`（引导数据）+ `console/console.js|css` + `screens/<id>/` |
| `src/**/index.ts` | 公开出口 | 每个切片一个（widgets/* · features/* · entities/* · shared/*）：外部只从切片根导入，不深挖 `model/`、`ui/` |

## 依赖规则（单向，禁止反向）

```
app → pages → widgets → features → entities → shared
```

- 只能依赖「本层」或「更下层」；`shared` 不依赖任何上层，`entities` 不依赖 `features` 及以上。
- 只有 `shared/api` 发 HTTP；`pages` / `widgets` / `features` 一律经它取数。
- **跨切片只走公开出口**：`from "../../entities/node"`、`from "../shared/types"`，不写 `entities/node/ui/...`；同一片内部才用相对深路径（避免「切片 → index → 自己」成环）。
- **features 之间不互相 import**（只许经 shared 或上层编排）。
- 只有画布构件 `widgets/flow-canvas` 与节点 UI `entities/node/ui` 用 `@xyflow/react`；节点外观与属性渲染与编辑器同源。
- 节点按家族（`entities/node/model/families.ts`：通用 / 功能 / 网络 / 数据源 / 序列 / 解析 / 存储 / 显示）归类，
  界面与外部 AI 读家族抽象，不直接扫能力目录。

## 构建

```bash
npm install
npm run build      # 重新生成 dist/console/console.js + dist/console/console.css（网关直接托管）
npm run typecheck  # tsc --noEmit
```

`npm run dev` 起 Vite 开发服务器（端口 5174，`/flows` `/nodes` `/manifest` `/health` `/screens` 代理到网关 8084）；
开发入口没有引导数据（`window.__GATEWAY_CONSOLE__`），要看真实运行请直接开网关 `http://127.0.0.1:8084/`。

## 源码规则

- `src/**` 由编辑器在预览/发布时 vendor 写入（与编辑器仓 `src/runtime/console` + 共享 UI 同一份源码，只做路径重映射与相对 import 改写），**预览会覆盖**：要改界面请在编辑器里改控制台源码并重新发布/预览。
- `dist/index.html` 的引导数据（`window.__GATEWAY_CONSOLE__`）与 `dist/screens/<id>/` 由编辑器按工程生成，不手改。
- 大屏数据真源在工程根 `gateway/screens/<id>.json`（清单 `gateway/screens/index.json`）。

## 本地验证

产品包解压后运行 `./run.sh`（Windows 为 `run.bat`）启动单进程网关，浏览器打开 `http://<IP>:8084/` 看到流程节点运行图（首页）；大屏运行画面在 `/screens/<id>/index.html`，由流程里的「空间大屏」节点打开。
流程图里配了 `http in` 节点（url=/api/xxx）后，`POST /api/xxx` 会投进流程并由 `http response` 回包。
