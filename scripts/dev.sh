#!/usr/bin/env bash
# Start the three services together for development and stop all of them when
# any one of them stops.
#
# Usage: scripts/dev.sh        (normally through `make dev`)
#
# - Each service is a direct child of this script, so Ctrl+C and `kill` reach
#   all of them, and the exit of one takes the others down instead of leaving
#   half an application running.
# - Output is prefixed with the service name and also written to logs/dev-*.log.
# - MySQL and Redis are started when they are not running: the application
#   cannot work without them, and starting them is idempotent.
# - Nothing from .env is sourced or printed here. Each service reads .env itself.
set -euo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
source "$SELF_DIR/lib.sh"

# The tools are installed under the home directory and are not on every shell's PATH.
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"

NAMES=(backend ai web)
PORTS=(8000 8001 5173)
LABELS=(后端 AI服务 前端)
COLORS=(36 35 32)
PIDS=()

BACKEND_BIN="$REPO_ROOT/backend/target/debug/estudy-backend"

# --------------------------------------------------------------------------------------
# pre-flight
# --------------------------------------------------------------------------------------

preflight() {
    local port owner

    [ -f "$REPO_ROOT/.env" ] || die "找不到 .env。请先运行 make setup。"

    command -v cargo >/dev/null 2>&1 || die "找不到 cargo。请先安装 Rust 工具链（见 docs/dev/setup.md）。"
    [ -x "$REPO_ROOT/ai-service/.venv/bin/python" ] || die "AI 服务的虚拟环境不存在。请运行 make setup。"
    [ -x "$REPO_ROOT/web/node_modules/.bin/vite" ] || die "前端依赖没有安装。请运行 make setup，或在 web/ 下执行 npm install。"

    # Checked before anything is started, so that the ports are free by construction.
    for port in "${PORTS[@]}"; do
        if port_in_use "$port"; then
            owner="$(port_owner "$port")"
            die "端口 ${port} 已经被进程占用（${owner}），可能是上一次没有退出的服务。请先停掉它（kill ${owner##*:}），再重新运行。"
        fi
    done

    # Compiled before the services start: a build error should be the only output,
    # not three services being started and stopped around it.
    step "编译后端"
    cargo build --quiet --manifest-path "$REPO_ROOT/backend/Cargo.toml"

    step "检查 MySQL 和 Redis"
    "$REPO_ROOT/infra/local/ctl.sh" up
}

# --------------------------------------------------------------------------------------
# output
# --------------------------------------------------------------------------------------

# prefix_lines <name> <color>: copy input to output, each line tagged with the service.
prefix_lines() {
    local name="$1" color="$2" line tag
    if [ -t 1 ]; then tag="\033[0;${color}m[${name}]\033[0m"; else tag="[${name}]"; fi
    while IFS= read -r line; do
        printf '%b %s\n' "$tag" "$line"
    done
}

# --------------------------------------------------------------------------------------
# lifecycle
# --------------------------------------------------------------------------------------

# start_service <index> <directory> <command...>
start_service() {
    local index="$1" dir="$2" name="${NAMES[$1]}"
    shift 2
    # The subshell execs into the service, so the PID recorded below is the service's own.
    (
        cd "$dir"
        exec "$@" < /dev/null > >(tee "$REPO_ROOT/logs/dev-${name}.log" | prefix_lines "$name" "${COLORS[$index]}") 2>&1
    ) &
    PIDS+=($!)
}

# stop_pid <pid>: ask once, wait up to ten seconds, then force.
stop_pid() {
    local pid="$1" waited=0
    kill -TERM "$pid" 2>/dev/null || true
    # The loop prints nothing of its own, so its stderr is dropped: bash would
    # otherwise report, in its own words, that a service it was just asked to
    # stop ended by a signal.
    while kill -0 "$pid" 2>/dev/null; do
        if [ "$waited" -ge 50 ]; then
            kill -KILL "$pid" 2>/dev/null || true
            break
        fi
        sleep 0.2
        waited=$((waited + 1))
    done 2>/dev/null
    wait "$pid" 2>/dev/null || true
}

shutdown() {
    local pid
    trap - INT TERM HUP EXIT
    for pid in ${PIDS[@]+"${PIDS[@]}"}; do stop_pid "$pid"; done
    PIDS=()
}

# on_signal <exit-code>: 128 plus the signal number, as shells report a signal death.
on_signal() {
    trap - INT TERM HUP EXIT
    printf '\n'
    info "正在停止全部服务…"
    shutdown
    exit "$1"
}

# http_status <url>: the status code of a GET, or 000 when nothing answered.
http_status() {
    curl -s -o /dev/null -w '%{http_code}' --max-time 2 "$1" 2>/dev/null || printf '000'
}

# wait_until_ready: report each service once it answers. A service that exits,
# or that does not answer within a minute, takes the others down with an explanation.
wait_until_ready() {
    local deadline=$((SECONDS + 60)) index ready=0 status probe
    while [ "$ready" -lt 3 ]; do
        for index in 0 1 2; do
            [ -n "${READY[$index]:-}" ] && continue
            kill -0 "${PIDS[$index]}" 2>/dev/null || report_exit "$index"
            probe=readyz
            [ "$index" -ne 2 ] || probe=""
            status="$(http_status "http://127.0.0.1:${PORTS[$index]}/${probe}")"
            if [ "$status" = "200" ]; then
                READY[$index]=1
                ready=$((ready + 1))
                info "${LABELS[$index]} 已就绪：http://127.0.0.1:${PORTS[$index]}"
            fi
        done
        [ "$ready" -lt 3 ] || break
        if [ "$SECONDS" -ge "$deadline" ]; then
            for index in 0 1 2; do
                [ -n "${READY[$index]:-}" ] && continue
                warn "${LABELS[$index]}（${NAMES[$index]}）在 60 秒内没有就绪。它最后的输出："
                tail -n 15 "$REPO_ROOT/logs/dev-${NAMES[$index]}.log" | sed 's/^/    /' >&2 || true
            done
            exit 1
        fi
        sleep 1
    done
}

# report_exit <index>: say which service exited and why, then stop the others.
report_exit() {
    local index="$1" status=0
    wait "${PIDS[$index]}" 2>/dev/null || status=$?
    warn "${LABELS[$index]}（${NAMES[$index]}）已退出，退出码 ${status}。其余服务一并停止。"
    warn "它的最后几行输出："
    tail -n 15 "$REPO_ROOT/logs/dev-${NAMES[$index]}.log" | sed 's/^/    /' >&2 || true
    exit 1
}

# --------------------------------------------------------------------------------------
# main
# --------------------------------------------------------------------------------------

main() {
    local index
    preflight
    mkdir -p "$REPO_ROOT/logs"

    # Started as a background job from another script, bash makes this script ignore
    # SIGINT from the start, and an ignored signal cannot be trapped. Stopping it then
    # takes a SIGTERM (`kill`), which always works.
    trap 'on_signal 130' INT
    trap 'on_signal 143' TERM
    trap 'on_signal 129' HUP
    trap shutdown EXIT

    step "启动三个服务"
    start_service 0 "$REPO_ROOT" "$BACKEND_BIN" serve
    start_service 1 "$REPO_ROOT/ai-service" "$REPO_ROOT/ai-service/.venv/bin/python" -m app.main
    start_service 2 "$REPO_ROOT/web" "$REPO_ROOT/web/node_modules/.bin/vite"

    wait_until_ready

    printf '\n'
    info "全部就绪。前端 http://127.0.0.1:5173 ，后端 http://127.0.0.1:8000 ，AI 服务仅本机 http://127.0.0.1:8001"
    info "按 Ctrl+C 停止全部服务。修改代码后需要重新运行本命令。"

    while :; do
        for index in 0 1 2; do
            kill -0 "${PIDS[$index]}" 2>/dev/null || report_exit "$index"
        done
        sleep 1
    done
}

main
