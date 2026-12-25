#!/usr/bin/env bash
# shellcheck shell=bash
# Create or complete .env from .env.example.
#
# - Never overwrites a value that is already set in .env.
# - Replaces __GENERATE__ with a random secret, __HOME__ with $HOME and
#   __DETECT_MYSQL__ with the detected MySQL installation directory.
# - Keeps keys that exist in .env but not in the template.
set -euo pipefail

source "$(dirname "$0")/lib.sh"

TEMPLATE="$REPO_ROOT/.env.example"
TARGET="$REPO_ROOT/.env"
[ -f "$TEMPLATE" ] || die "找不到 .env.example"

detect_mysql_basedir() {
    local candidate
    # shellcheck disable=SC2066
    for candidate in "$HOME"/.local/mysql-*/bin/mysqld /usr/local/mysql/bin/mysqld /opt/homebrew/bin/mysqld /opt/homebrew/opt/mysql*/bin/mysqld; do
        if [ -x "$candidate" ]; then
            (cd "$(dirname "$candidate")/.." && pwd)
            return 0
        fi
    done
    return 1
}

resolve_value() {
    # resolve_value <template-value>
    local template="$1" detected
    case "$template" in
        __GENERATE__) random_token 32 ;;
        __DETECT_MYSQL__)
            detected="$(detect_mysql_basedir)" || die "没有找到 MySQL 程序。请在 .env 里手动设置 ESTUDY_MYSQL_BASEDIR。"
            printf '%s' "$detected" ;;
        __HOME__*) printf '%s' "$HOME${template#__HOME__}" ;;
        *) printf '%s' "$template" ;;
    esac
}

if [ -f "$TARGET" ]; then
    info ".env 已存在，只补齐缺失的项。"
else
    info "从 .env.example 生成 .env。"
fi

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT

generated=0
while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
        '' | '#'*) printf '%s\n' "$line" ;;
        *=*)
            key="${line%%=*}"
            template_value="${line#*=}"
            existing="$(dotenv_get "$key")"
            if [ -n "$existing" ] || [ -z "$template_value" ]; then
                # Already set by the user, or the template itself is empty.
                printf '%s=%s\n' "$key" "$existing"
            else
                printf '%s=%s\n' "$key" "$(resolve_value "$template_value")"
                generated=$((generated + 1))
            fi
            ;;
        *) die ".env.example 中有无法识别的行：$line" ;;
    esac
done < "$TEMPLATE" > "$tmp"

# Keep keys that exist in .env but not in the template (added by the user).
if [ -f "$TARGET" ]; then
    extra_keys="$(grep -E '^[A-Za-z_][A-Za-z0-9_]*=' "$TARGET" | cut -d= -f1 || true)"
    while IFS= read -r key; do
        [ -n "$key" ] || continue
        grep -qE "^${key}=" "$tmp" || printf '%s=%s\n' "$key" "$(dotenv_get "$key")" >> "$tmp"
    done <<< "$extra_keys"
fi

umask 077
mv "$tmp" "$TARGET"
trap - EXIT
info "完成：新写入 $generated 项，文件权限 600。"
