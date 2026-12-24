#!/usr/bin/env bash
# 交叉编译矩阵：把网关守护进程编到多平台。每个 target 需先装对应 Rust std：
#   rustup target add <triple>；Linux 交叉还需 cross 或目标 toolchain。
set -euo pipefail
cd "$(dirname "$0")"

MANIFEST=backend/Cargo.toml
OUT=dist-targets
mkdir -p "$OUT"

TARGETS=(
  "aarch64-apple-darwin"          # macOS Apple Silicon
  "x86_64-apple-darwin"           # macOS Intel
  "x86_64-unknown-linux-gnu"       # Linux x86_64
  "aarch64-unknown-linux-gnu"      # Linux ARM64（边缘/终端常见）
  "x86_64-pc-windows-gnu"          # Windows x86_64（需 mingw-w64）
)

TARGET="${1:-}"
if [ -n "$TARGET" ]; then TARGETS=("$TARGET"); fi

for t in "${TARGETS[@]}"; do
  echo "[gateway] building target: $t"
  if command -v cross >/dev/null 2>&1; then
    cross build --release --manifest-path "$MANIFEST" --target "$t"
  else
    cargo build --release --manifest-path "$MANIFEST" --target "$t"
  fi
  bin="backend/target/$t/release/${PROJECT_NAME:-gateway}"
  if [ -f "$bin" ]; then cp "$bin" "$OUT/${PROJECT_NAME:-gateway}-$t"; fi
done
echo "[gateway] 产物在 $OUT/；用 GATEWAY_BIND 环境变量配监听地址"
