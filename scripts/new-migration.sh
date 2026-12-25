#!/usr/bin/env bash
# Create a new, empty database migration file.
#
# Usage: make new-migration NAME=add_users_table
#
# Migration files are appended in timestamp order and never edited afterwards:
# a file that has run somewhere else can no longer be changed.
set -euo pipefail

source "$(dirname "$0")/lib.sh"

name="${1:-}"
if ! [[ "$name" =~ ^[a-z][a-z0-9_]*$ ]]; then
    die "迁移名称只能用小写字母、数字和下划线，并以字母开头，例如 add_users_table（收到的是：'$name'）"
fi

dir="$REPO_ROOT/backend/migrations"
mkdir -p "$dir"
file="$dir/$(date +%Y%m%d%H%M%S)_${name}.sql"
[ -e "$file" ] && die "同一秒内已经创建过迁移，请再试一次：$file"

cat > "$file" <<SQL
-- $(echo "$name" | tr '_' ' ')
--
-- 写清楚这张表或这项变更的用途，以及为什么需要它。
-- 已在别处执行过的迁移文件不能再修改：需要纠正时，新增一个迁移。

SQL

info "已创建 ${file#"$REPO_ROOT/"}"
