#!/usr/bin/env bash
# shellcheck shell=bash
# Verify that every tool, config file and port the project needs is ready.
# Exit status is non-zero when something blocks `make dev`.
set -uo pipefail

source "$(dirname "$0")/lib.sh"

failures=0
notes=0

tool_ok() { info "ok      $1  ($2)"; }
tool_missing() { warn "缺失    $1 —— $2"; failures=$((failures + 1)); }

version_at_least() {
    # version_at_least <have> <want>: compares dotted numeric prefixes.
    local have="$1" want="$2" i part_h part_w
    have="${have#[vV]}"
    for i in 1 2 3; do
        part_h="$(echo "$have" | cut -d. -f"$i" | tr -cd '0-9')"
        part_w="$(echo "$want" | cut -d. -f"$i" | tr -cd '0-9')"
        part_h="${part_h:-0}"
        part_w="${part_w:-0}"
        if [ "$part_h" -gt "$part_w" ]; then return 0; fi
        if [ "$part_h" -lt "$part_w" ]; then return 1; fi
    done
    return 0
}

check_tool() {
    # check_tool <name> <version-args> <minimum-version|-> <install-hint>
    local name="$1" version_args="$2" minimum="$3" hint="$4" path version
    if ! path="$(command -v "$name")"; then
        tool_missing "$name" "$hint"
        return
    fi
    version="$("$path" $version_args 2>/dev/null | head -1)"
    if [ "$minimum" != "-" ] && ! version_at_least "$version" "$minimum"; then
        tool_missing "$name" "需要 >= ${minimum}，当前 ${version}。$hint"
        return
    fi
    tool_ok "$name" "${version:-installed}"
}

step "工具"
check_tool cargo "--version" 1.100 "安装 Rust: https://rustup.rs （不要修改 PATH，链接会放在 ~/.local/bin）"
check_tool rustc "--version" 1.100 "同上"
check_tool cargo-fmt "--version" - "rustup component add rustfmt"
check_tool cargo-clippy "--version" - "rustup component add clippy"
check_tool uv "--version" - "安装 uv: https://docs.astral.sh/uv/getting-started/installation/"
check_tool node "--version" 24.0 "安装 Node.js 24 或更高版本"
check_tool npm "--version" - "随 Node.js 一起安装"
check_tool redis-server "--version" - "运行 scripts/install-redis.sh"
check_tool redis-cli "--version" - "运行 scripts/install-redis.sh"
check_tool openssl "version" - "macOS 自带；缺失时检查命令行工具"
check_tool perl "-e 1" - "macOS 自带"

step "MySQL 程序"
mysql_basedir="$(dotenv_get ESTUDY_MYSQL_BASEDIR)"
if [ -z "$mysql_basedir" ]; then
    warn "未配置  ESTUDY_MYSQL_BASEDIR —— 运行 make setup"
    failures=$((failures + 1))
elif [ -x "$mysql_basedir/bin/mysqld" ] && [ -x "$mysql_basedir/bin/mysql" ]; then
    tool_ok "mysqld" "$("$mysql_basedir/bin/mysqld" --version 2>/dev/null | sed -E 's/.*Ver ([0-9.]+).*/\1/') ($mysql_basedir)"
else
    warn "找不到  $mysql_basedir/bin/mysqld —— 请修正 .env 里的 ESTUDY_MYSQL_BASEDIR"
    failures=$((failures + 1))
fi

step "配置"
if [ ! -f "$REPO_ROOT/.env" ]; then
    warn "缺失    .env —— 运行 make setup 生成"
    failures=$((failures + 1))
else
    placeholders="$(grep -v '^[[:space:]]*#' "$REPO_ROOT/.env" | grep -c '__GENERATE__\|__HOME__\|__DETECT_MYSQL__' || true)"
    if [ "${placeholders:-0}" -gt 0 ]; then
        warn "异常    .env 里还有 $placeholders 个占位值 —— 运行 scripts/render-env.sh"
        failures=$((failures + 1))
    else
        tool_ok ".env" "无占位值"
    fi
    for key in ESTUDY_DATABASE__PASSWORD ESTUDY_MIGRATION__PASSWORD ESTUDY_REDIS__PASSWORD ESTUDY_AUTH__JWT_SECRET ESTUDY_AI__INTERNAL_TOKEN ESTUDY_MYSQL_ROOT_PASSWORD; do
        value="$(dotenv_get "$key")"
        if [ "${#value}" -lt 32 ]; then
            warn "异常    $key 长度不足 32 —— 运行 scripts/render-env.sh 或手动换成强密钥"
            failures=$((failures + 1))
        fi
    done
fi

step "端口（被占用不一定是问题：项目自己的实例在运行时就会占用）"
for spec in "8000:Rust 后端" "8001:AI 服务" "5173:前端开发服务器" "3307:项目 MySQL" "6379:项目 Redis"; do
    port="${spec%%:*}"
    label="${spec#*:}"
    if port_in_use "$port"; then
        warn "占用    $port ($label)：$(port_owner "$port")"
        notes=$((notes + 1))
    else
        info "空闲    $port ($label)"
    fi
done

echo
if [ "$failures" -gt 0 ]; then
    die "有 $failures 项未就绪。"
fi
info "环境检查通过。"
[ "$notes" -eq 0 ] || info "有 $notes 个端口已被占用，启动前请确认它们是谁。"
