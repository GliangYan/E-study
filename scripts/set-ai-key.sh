#!/usr/bin/env bash
# shellcheck shell=bash
# Write the Aliyun Bailian API key into .env without showing it.
#
#   make ai-key               paste the key; nothing is echoed
#   make ai-key < key-file    read it from a file
#
# Only AI_LLM_API_KEY is written. Illustrations and speech are on Bailian by
# default too, where the same key opens them (`media_key` in
# ai-service/app/config.py).
#
# The key is never printed and never handed to another program: the file is
# rewritten with the shell's own `printf`, and stays at mode 600.
set -euo pipefail

source "$(dirname "$0")/lib.sh"

ENV_FILE="$REPO_ROOT/.env"
KEY_NAME="AI_LLM_API_KEY"
KEY_VALUE=""

[ -f "$ENV_FILE" ] || die "找不到 .env。请先运行 make setup。"

read_key() {
    local key
    if [ -t 0 ]; then
        read -r -s -p "粘贴百炼 API Key（不会回显），然后按回车: " key
        printf '\n'
    else
        # `read` reports failure at a file's end, with or without a last newline.
        IFS= read -r key || true
    fi
    KEY_VALUE="${key//[[:space:]]/}"
}

check_key() {
    local lowered
    # 16 to 128 characters, from the alphabet API keys are made of.
    [[ "$KEY_VALUE" =~ ^[A-Za-z0-9._-]{16,128}$ ]] || die "这不像一把 API Key（应当是 16 位以上的字母、数字、点和横线）。没有改动。"
    lowered="$(printf '%s' "$KEY_VALUE" | tr '[:upper:]' '[:lower:]')"
    case "$lowered" in
        your* | *changeme* | *placeholder* | *example*) die "这是一个占位值，不是真的密钥。没有改动。" ;;
    esac
    # Bailian's keys start with "sk-": say so when it does not look like one,
    # but keep what was pasted — the alphabet check above is what is enforced.
    case "$KEY_VALUE" in
        sk-*) ;;
        *)
            warn "它不是 sk- 开头的格式。百炼的密钥通常是；如果粘贴错了，再运行一次即可。"
            ;;
    esac
}

write_key() {
    local tmp line wrote=0
    tmp="$(mktemp)"
    trap 'rm -f "$tmp"' EXIT
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in
            "$KEY_NAME"=*)
                # The key goes where the line was; a repeated line is dropped.
                if [ "$wrote" -eq 0 ]; then
                    printf '%s=%s\n' "$KEY_NAME" "$KEY_VALUE"
                    wrote=1
                fi
                ;;
            *) printf '%s\n' "$line" ;;
        esac
    done < "$ENV_FILE" > "$tmp"
    [ "$wrote" -eq 1 ] || printf '%s=%s\n' "$KEY_NAME" "$KEY_VALUE" >> "$tmp"
    chmod 600 "$tmp"
    mv "$tmp" "$ENV_FILE"
    trap - EXIT
}

read_key
[ -n "$KEY_VALUE" ] || die "没有读到密钥。没有改动。"
check_key

current="$(dotenv_get "$KEY_NAME")"
if [ "$current" = "$KEY_VALUE" ]; then
    info ".env 里已经是这把密钥，没有改动。"
    exit 0
fi
if [ -n "$current" ] && [ -t 0 ]; then
    read -r -p ".env 里已经有一把密钥，要替换掉吗？[y/N] " answer
    case "$answer" in
        y | Y | yes) ;;
        *) die "没有改动。" ;;
    esac
fi

write_key
# Keys that a newer .env.example knows about and this .env does not have yet.
"$REPO_ROOT/scripts/render-env.sh" >/dev/null

info "已写入 .env（${KEY_NAME}，没有回显）。"
models=""
if command -v uv >/dev/null 2>&1; then
    # What the service will now use, read from the configuration only: no
    # model is called and no key is shown. Its failure is not this step's.
    models="$(cd "$REPO_ROOT/ai-service" && uv run --no-sync python -c 'from app.config import Settings; print(Settings.load().models())' 2>/dev/null)" || models=""
fi
[ -z "$models" ] || info "AI 服务现在会使用：$models"
info "重启 AI 服务后生效（make dev-ai）。"
