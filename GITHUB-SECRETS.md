# GitHub Actions 凭据说明

本工程的 `.github/workflows/build.yml` 负责多平台编译与发布。凭据规则：

- **编译**：直接用 Actions 自带的 `${{ secrets.GITHUB_TOKEN }}`，无需你手动配置。
- **本地 push 到仓库**：用你自己的 GitHub 个人访问令牌（PAT），只在本机 Git 凭据里保存，
  **绝不写进本工程任何文件**。
- 仓库地址与分支在 `gateway/github-config.json`，由新建网关时填写，可随时改后重新发布。

## 触发方式

- push 到 `main` 分支：自动编译 Linux/Windows 两平台产物，上传为 artifact 供下载。
- 需要重编但不想产生新提交时：Actions 页选 `Build gateway-test` → Run workflow（手动触发）。
- 单通道：版本标识就是 `TEST-<run号>`，不再打 tag 发 Release；需要长期留存就把产物拉到本机 `releases/`。

## 下载产物

GitHub 仓库 Actions 页 → 选一次成功 run → Artifacts 下载对应平台产品包，解压后跑 `run.sh`（Windows `run.bat`）即启动，浏览器访问 `http://<IP>:8084/` 看流程节点运行图。
