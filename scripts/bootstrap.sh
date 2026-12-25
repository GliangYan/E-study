#!/usr/bin/env bash
# `make setup`: bring a fresh machine to the state where `make dev` works.
#
# Safe to re-run at any time: it never regenerates an existing secret and never
# touches data that already exists.
#
# On a network where PyPI or GitHub are slow or blocked, go through a proxy:
#   https_proxy=http://127.0.0.1:8080 make setup
set -euo pipefail

source "$(dirname "$0")/lib.sh"

step "1/5 生成 .env"
"$REPO_ROOT/scripts/render-env.sh"

step "2/5 安装 Redis（如需要）"
if ! command -v redis-server >/dev/null 2>&1; then
    "$REPO_ROOT/scripts/install-redis.sh"
else
    info "redis-server 已安装（$(redis-server --version)）"
fi

step "3/5 检查工具、配置和端口"
"$REPO_ROOT/scripts/check-env.sh"

step "4/5 启动本机 MySQL 与 Redis"
"$REPO_ROOT/infra/local/ctl.sh" up

step "5/5 安装依赖并迁移数据库"
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"

# `npm ci` installs exactly what package-lock.json pins, so every machine gets
# the same dependencies.
(cd "$REPO_ROOT/web" && npm ci --no-fund --no-audit)
(cd "$REPO_ROOT/ai-service" && uv sync --all-groups)
(cd "$REPO_ROOT/backend" && cargo build --quiet)
"$REPO_ROOT/backend/target/debug/estudy-backend" migrate
"$REPO_ROOT/backend/target/debug/estudy-backend" migrate --database estudy_test

echo
info "准备完成。运行 make dev 启动三个服务。"
