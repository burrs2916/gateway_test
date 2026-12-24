#!/usr/bin/env bash
# 网关工程统一命令面（雏形）。基座化完成后由平台按基座版本刷新本文件。
set -euo pipefail
cd "$(dirname "$0")"

case "${1:-}" in
  dev)
    echo "[gateway] starting backend (axum dev server on 127.0.0.1:8084)…"
    cargo run --manifest-path backend/Cargo.toml
    ;;
  build)
    cargo build --release --manifest-path backend/Cargo.toml
    ;;
  *)
    echo "usage: ./start.sh {dev|build}"
    exit 1
    ;;
esac
