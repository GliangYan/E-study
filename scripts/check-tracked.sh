#!/usr/bin/env bash
# Fail when an ignore rule keeps a file of the project out of git.
#
# Usage: scripts/check-tracked.sh
#
# A rule written for a runtime directory also matches a directory of that name
# anywhere ("logs/" hid the whole of web/src/pages/system/logs/), and nothing
# else reports it: the files are on disk, so every check passes on the machine
# that has them, and only a fresh clone finds them missing. So look at what git
# ignores and refuse to pass while anything that looks like part of the project
# is in there. Outside a git repository there is nothing to check.
set -uo pipefail

source "$(dirname "$0")/lib.sh"
cd "$REPO_ROOT"

git rev-parse --show-toplevel >/dev/null 2>&1 || {
    info "跳过    不在 git 仓库里，没有东西可查"
    exit 0
}

# Directories that hold nothing but what the tools and the scripts write at
# run time. Whatever is ignored inside them is meant to be ignored.
RUNTIME='(^(\.runtime/|infra/local/\.runtime/|logs/|data/|web/node_modules/|tools/world/node_modules/|web/dist(-pages|-vercel)?/|web/coverage/|backend/target/|ai-service/\.venv/|\.idea/|\.vscode/)|(^|/)(__pycache__|\.mypy_cache|\.pytest_cache|\.ruff_cache|\.vite|[^/]*\.egg-info)/)'
# A file counts as part of the project by what it is called.
SOURCE='\.(rs|py|sh|sql|toml|ts|tsx|js|jsx|mjs|cjs|json|css|scss|html|svg|yml|yaml|md)$'

hidden="$(
    git ls-files --others --ignored --exclude-standard |
        grep -Ev "$RUNTIME" |
        grep -E "$SOURCE" || true
)"

if [ -z "$hidden" ]; then
    info "ok      没有源文件被忽略规则挡在 git 外面"
    exit 0
fi

warn "这些文件在磁盘上，却被忽略规则挡在 git 外面；换一个地方克隆就没有它们："
printf '%s\n' "$hidden" | git check-ignore -v --stdin | sed 's/^/        /' >&2
warn "要让它们进仓库：改掉那条规则（目录规则从仓库根目录写起，如 /logs/），或 git add -f <路径>。"
exit 1
