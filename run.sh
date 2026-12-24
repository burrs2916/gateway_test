#!/usr/bin/env bash
# 独立网关运行脚本（Linux/macOS）：前台启动单进程网关（后端+前端+大屏），
# 外部可经 systemd/supervisor 管理本进程；GATEWAY_BIND 可覆盖监听地址。
set -euo pipefail
cd "$(dirname "$0")"
BIN="gateway-test"
if [ ! -x "$BIN" ]; then echo "[gateway] 未找到二进制 ${BIN}，请确认包完整" >&2; exit 1; fi
BIND="${GATEWAY_BIND:-0.0.0.0:8084}"
echo "[gateway] 启动 ${BIN}，监听 ${BIND}，浏览器访问 http://<IP>:8084/"
exec env GATEWAY_BIND="$BIND" "./$BIN" "$@"
