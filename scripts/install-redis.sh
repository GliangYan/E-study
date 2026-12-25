#!/usr/bin/env bash
# shellcheck shell=bash
# Build and install a specific Redis release into ~/.local/redis-<version>.
#
# Usage: scripts/install-redis.sh
# Environment:
#   REDIS_VERSION  (default: pinned version below)
#   REDIS_SHA256   (default: pinned digest below; from the GitHub release)
#   https_proxy / http_proxy  optional, used for the download
#
# The tarball is verified against the release digest before anything is built.
# Nothing in this script touches the shell profile: executables are linked into
# ~/.local/bin, which is expected to already be on PATH.
set -euo pipefail

source "$(dirname "$0")/lib.sh"

REDIS_VERSION="${REDIS_VERSION:-8.12.2}"
REDIS_SHA256="${REDIS_SHA256:-29541480b7c953f555e18f0405fa3444a4df60e0140fcbfb7064d151b528d29a}"
INSTALL_ROOT="$HOME/.local"
INSTALL_DIR="$INSTALL_ROOT/redis-$REDIS_VERSION"
URL="https://github.com/redis/redis/releases/download/$REDIS_VERSION/redis-full-$REDIS_VERSION.tar.gz"

if [ -x "$INSTALL_DIR/bin/redis-server" ]; then
    info "Redis $REDIS_VERSION 已安装在 $INSTALL_DIR"
    exit 0
fi

for tool in curl tar shasum make cc; do
    command -v "$tool" >/dev/null 2>&1 || die "缺少 ${tool}。macOS 上请先执行: xcode-select --install"
done

work="$(mktemp -d "${TMPDIR:-/tmp}/estudy-redis-build.XXXXXX")"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/dl" "$work/src"

step "下载 Redis $REDIS_VERSION"
curl -sSfL -o "$work/dl/redis.tar.gz" "$URL"
step "校验 sha256"
printf '%s  %s\n' "$REDIS_SHA256" "$work/dl/redis.tar.gz" | shasum -a 256 -c - >/dev/null \
    || die "sha256 不匹配，下载的文件可能已损坏。"
info "校验通过"

step "编译 redis-server 与 redis-cli"
tar -xzf "$work/dl/redis.tar.gz" -C "$work/src"
src_dir="$(ls -d "$work"/src/* | head -1)"
# MALLOC=libc is the configuration Redis documents for macOS.
make -C "$src_dir" -j"$(sysctl -n hw.ncpu)" MALLOC=libc BUILD_TLS=no redis-server redis-cli >/dev/null
[ -x "$src_dir/src/redis-server" ] && [ -x "$src_dir/src/redis-cli" ] || die "编译失败：找不到产物。"

step "安装到 $INSTALL_DIR"
mkdir -p "$INSTALL_DIR/bin"
cp "$src_dir/src/redis-server" "$src_dir/src/redis-cli" "$INSTALL_DIR/bin/"
mkdir -p "$INSTALL_ROOT/bin"
for bin in redis-server redis-cli; do
    if [ ! -e "$INSTALL_ROOT/bin/$bin" ]; then
        ln -s "$INSTALL_DIR/bin/$bin" "$INSTALL_ROOT/bin/$bin"
    fi
done

info "完成：$("$INSTALL_DIR/bin/redis-server" --version)"
