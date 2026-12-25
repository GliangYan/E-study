#!/usr/bin/env bash
# Download ECDICT's ecdict.csv into the data directory, outside the repository.
#
# Usage:
#   make fetch-ecdict          (normally through this; https_proxy and http_proxy
#                               in the environment are used for the download)
#   scripts/fetch-ecdict.sh
#
# - The file is 66 MB and MIT-licensed (skywind3000/ECDICT). It is too large
#   for git, so it lives in the data directory; `make import-ecdict` reads it
#   from there.
# - It is not downloaded again while the file that is there is whole: its
#   SHA-256 is compared with the file the design was written against.
# - A file that differs from that one is kept, and a line says so: the word
#   counts written in the design may no longer hold.
# - ESTUDY_DATA_DIR  where it goes (default ~/.local/var/estudy, the place the
#                    service keeps its data too).
# - ECDICT_URL       another address to download it from.
# - Nothing secret is read or printed.
set -euo pipefail

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

URL="${ECDICT_URL:-https://raw.githubusercontent.com/skywind3000/ECDICT/master/ecdict.csv}"
DATA_DIR="${ESTUDY_DATA_DIR:-$HOME/.local/var/estudy}"
FILE="$DATA_DIR/imports/ecdict/ecdict.csv"
# The file of 2026-12-11, the one the numbers in the design were counted on.
KNOWN_SHA256="d1ecbdf9ee2b920afb6f430ca6b6bb9f559588cf0dff86e04bd255f9390843cc"

for tool in curl shasum; do
    command -v "$tool" >/dev/null 2>&1 || die "找不到 ${tool}。"
done

sha_of() { shasum -a 256 "$1" | awk '{print $1}'; }

if [ -f "$FILE" ]; then
    step "检查已有的词库文件"
    if [ "$(sha_of "$FILE")" = "$KNOWN_SHA256" ]; then
        info "词库文件已经是设计里核对过的那一份，不用重新下载：${FILE}"
        info "下一步：make import-ecdict"
        exit 0
    fi
    info "已有的那一份和设计里核对过的不是同一个文件，重新下载。"
fi

step "下载 ECDICT"
mkdir -p "$(dirname "$FILE")"
# Into a file of its own first, so that a download that stops half-way never
# leaves a broken file under the real name.
partial="${FILE}.part"
trap 'rm -f "$partial"' EXIT
# curl goes through https_proxy and http_proxy from the environment by itself.
curl -sSfL --retry 3 -o "$partial" "$URL"
mv "$partial" "$FILE"

step "校验"
size="$(wc -c < "$FILE" | tr -d ' ')"
sha="$(sha_of "$FILE")"
info "已下载：${FILE}（${size} 字节）"
info "SHA-256：${sha}"
if [ "$sha" != "$KNOWN_SHA256" ]; then
    warn "这份文件和设计文档第 5 节核对过的那一份（${KNOWN_SHA256}）不一样：词库更新了，各本词典的词数可能和设计里写的不一样。导入后请把打印的词数和设计 4.1 的表对一遍。"
fi
info "下一步：make import-ecdict"
