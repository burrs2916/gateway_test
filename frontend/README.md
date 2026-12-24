# frontend — Web 控制台（发布产物挂载点）

独立网关进程把 `frontend/dist/` 作为静态站点托管：未匹配 http in 端点的请求一律回退到这里
（SPA 路径回退 index.html）。本目录由 idaq-craft 编辑器发布画面时生成，**不手工维护**。
编辑画面请在编辑器画布上以组件方式拼装，选中组件可通过 Agent API 生成与后端的联动效果。

## 本地验证

产品包解压后运行 `./run.sh`（Windows 为 `run.bat`）启动单进程网关，浏览器打开 `http://<IP>:8084/` 看到流程节点运行图（首页），`view.html` 是组件视图画面；
`./start.sh dev` 从源码启动开发服务器后浏览器打开 `http://127.0.0.1:8084/`；
流程图里配了 `http in` 节点（url=/api/xxx）后，`POST /api/xxx` 会投进流程并由 `http response` 回包。
