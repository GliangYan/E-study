#!/usr/bin/env bash
# shellcheck shell=bash
# Shared helpers for the E study repository scripts.
#
# Rule of thumb for every script in this repository: never print a secret value.

# shellcheck disable=SC2034
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# Limit parallel Rust builds to keep memory usage manageable.
# Override with CARGO_BUILD_JOBS in the environment when more memory is available.
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

info() { printf '\033[32m[estudy]\033[0m %s\n' "$*"; }
warn() { printf '\033[33m[estudy]\033[0m %s\n' "$*" >&2; }
die() { printf '\033[31m[estudy]\033[0m %s\n' "$*" >&2; exit 1; }
step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }

# random_token <bytes>: url-safe random string (base64url alphabet, no padding).
random_token() {
    openssl rand -base64 "$1" | tr '+/' '-_' | tr -d '=\n'
}

# dotenv_get <KEY>: value of KEY from the last matching line of .env.
# The file is parsed, never sourced, so its content cannot run as shell code.
# Always exits 0; prints nothing when the key is absent.
dotenv_get() {
    if [ -f "$REPO_ROOT/.env" ]; then
        grep -E "^$1=" "$REPO_ROOT/.env" | tail -n 1 | cut -d= -f2- || true
    fi
    return 0
}

# require_env <KEY>: like dotenv_get, but fails with a clear message when unset.
require_env() {
    local value
    value="$(dotenv_get "$1")"
    [ -n "$value" ] || die "缺少环境变量 $1。请运行 make setup 生成 .env。"
    printf '%s' "$value"
}

# render_template <input> <output>: replace {{NAME}} with $NAME.
# An unreplaced {{...}} in the output is an error, so a missing variable can
# never produce a silently broken config file.
render_template() {
    local input="$1" output="$2" leftover
    perl -pe 's/\{\{([A-Za-z_][A-Za-z0-9_]*)\}\}/exists $ENV{$1} ? $ENV{$1} : "{{$1}}"/ge' "$input" > "$output"
    # `|| true`: "no placeholder left" is grep finding nothing, which must not
    # count as a failure under `set -e -o pipefail`.
    leftover="$(grep -o '{{[A-Za-z_][A-Za-z0-9_]*}}' "$output" | sort -u | tr '\n' ' ' || true)"
    [ -z "$leftover" ] || die "渲染 $output 时缺少变量：$leftover"
}

# port_in_use <port>: succeeds when a process holds the port.
#
# A socket that is bound but not accepting yet counts, because another process
# cannot bind it either; a service that is slow to start listening is in that
# state for seconds. Connections that merely lead *to* the port (it is their
# remote end) do not count.
port_in_use() {
    lsof -nP -iTCP:"$1" 2>/dev/null | awk 'NR > 1 && !/->/ { found = 1 } END { exit found ? 0 : 1 }'
}

# port_owner <port>: "command:pid" of the process holding the port, or "none".
port_owner() {
    { lsof -nP -iTCP:"$1" 2>/dev/null || true; } | awk 'NR > 1 && !/->/ && !found { print $1 ":" $2; found = 1 } END { if (!found) print "none" }'
}

# wait_for <description> <timeout-seconds> <command...>
wait_for() {
    local what="$1" timeout="$2"
    shift 2
    local waited=0
    until "$@" >/dev/null 2>&1; do
        sleep 1
        waited=$((waited + 1))
        [ "$waited" -lt "$timeout" ] || die "等待 $what 超时（${timeout} 秒）。"
    done
}
