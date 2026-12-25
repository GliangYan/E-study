#!/usr/bin/env bash
# Back up and restore the project's MySQL databases (127.0.0.1:3307).
#
# Usage:
#   scripts/backup-db.sh backup  [--database NAME] [--verify]
#   scripts/backup-db.sh restore <file> --database NAME [--force]
#
# - A backup is a consistent, non-blocking dump (--single-transaction) written to
#   ESTUDY_DATA_DIR/backups/<database>-<UTC time>.sql.gz, readable by its owner only.
#   The 30 newest backups of a database are kept.
# - --verify restores the new backup into estudy_backupcheck and compares table
#   names and row counts with the source: a backup that was never restored is a
#   hope, not a backup. That database exists only for this check and its content
#   is overwritten every time, so nothing else may rely on it.
# - Restoring into the business database `estudy` needs --force. Tables that are in
#   the dump replace the tables of the same name in the target; other tables stay.
#   MySQL cannot undo DDL, so a restore that fails halfway leaves the tables it had
#   already reached in their restored state: when in doubt, restore into a scratch
#   database first and look at it.
# - The administrator password comes from the file written by infra/local/ctl.sh
#   and never appears on a command line, so it does not show in the process list.
set -euo pipefail

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

KEEP=30
BUSINESS_DATABASE=estudy
VERIFY_DATABASE=estudy_backupcheck

ADMIN_CNF="$REPO_ROOT/infra/local/.runtime/mysql-admin.cnf"
BASEDIR="$(dotenv_get ESTUDY_MYSQL_BASEDIR)"
DATA_DIR="$(dotenv_get ESTUDY_DATA_DIR)"
MYSQL="$BASEDIR/bin/mysql"
MYSQLDUMP="$BASEDIR/bin/mysqldump"
BACKUP_DIR="$DATA_DIR/backups"

usage() {
    sed -n '4,6p' "$0" | sed 's/^# \{0,1\}//' >&2
}

# option_value <flag>: the argument that follows a flag, or a usage error.
option_value() {
    [ $# -ge 2 ] && [ -n "$2" ] || { usage; die "$1 后面缺少一个值。"; }
    printf '%s' "$2"
}

# valid_identifier <name>: a database name this script is willing to put in SQL.
valid_identifier() {
    case "$1" in
        '' | *[!a-z0-9_]* | [0-9]*) return 1 ;;
    esac
    return 0
}

# quote_ident <identifier>: safe inside backticks, whatever it contains.
quote_ident() { printf '%s' "${1//\`/\`\`}"; }

# sql <mysql arguments...>: run the client as the instance administrator.
sql() { "$MYSQL" --defaults-extra-file="$ADMIN_CNF" "$@"; }

# scalar <SQL>: the first column of every row, one per line.
scalar() { sql --batch --skip-column-names -e "$1"; }

# tables <database>: one table name per line.
tables() { scalar "SHOW TABLES FROM \`$(quote_ident "$1")\`"; }

# row_count <database> <table>: exact number of rows.
row_count() { scalar "SELECT COUNT(*) FROM \`$(quote_ident "$1")\`.\`$(quote_ident "$2")\`"; }

# table_count <database>
table_count() { tables "$1" | grep -c . || true; }

# --------------------------------------------------------------------------------------
# backup
# --------------------------------------------------------------------------------------

write_backup() { # write_backup <database>: prints the path of the new file
    local database="$1" file name
    mkdir -p "$BACKUP_DIR"
    chmod 700 "$BACKUP_DIR"
    # A dump holds user data: only its owner may read it.
    umask 077
    name="${database}-$(date -u +%Y%m%dT%H%M%SZ).sql.gz"
    file="$BACKUP_DIR/$name"

    "$MYSQLDUMP" --defaults-extra-file="$ADMIN_CNF" \
        --single-transaction --quick --hex-blob --set-gtid-purged=OFF \
        --no-tablespaces --default-character-set=utf8mb4 "$database" | gzip > "$file" ||
        { rm -f "$file"; die "备份 ${database} 失败，没有留下文件。"; }

    # mysqldump ends a complete dump with this line; a file without it was cut short.
    if ! gunzip -c "$file" | tail -n 1 | grep -q '^-- Dump completed'; then
        rm -f "$file"
        die "备份文件不完整（缺少结束标记），已删除。"
    fi
    printf '%s\n' "$file"
}

prune_backups() { # prune_backups <database>: delete backups beyond the newest KEEP
    local database="$1" old file removed=0
    # Only files named the way this script names them are ever removed. They are
    # ordered by name, which carries the UTC time: a copy with a fresh mtime must
    # not pass for a newer backup.
    old="$(ls -1 "$BACKUP_DIR/${database}"-[0-9]*T[0-9]*Z.sql.gz 2>/dev/null | sort -r | awk -v keep="$KEEP" 'NR > keep' || true)"
    [ -n "$old" ] || return 0
    while IFS= read -r file; do
        rm -f "$file"
        removed=$((removed + 1))
    done <<< "$old"
    info "清理了 ${removed} 个旧备份（每个库保留最近 ${KEEP} 个）。"
}

# --------------------------------------------------------------------------------------
# restore
# --------------------------------------------------------------------------------------

restore_file() { # restore_file <file> <database>
    gunzip -c "$1" | sql "$2"
}

# compare_with_source <source-database> <restored-database>: fail when they differ.
compare_with_source() {
    local source="$1" restored="$2" table expected actual mismatch=0 checked=0
    while IFS= read -r table; do
        [ -n "$table" ] || continue
        expected="$(row_count "$source" "$table")"
        actual="$(row_count "$restored" "$table" 2>/dev/null)" || actual="表不存在"
        checked=$((checked + 1))
        if [ "$expected" != "$actual" ]; then
            warn "不一致：表 ${table} 在源库有 ${expected} 行，恢复后有 ${actual}。"
            mismatch=$((mismatch + 1))
        fi
    done <<< "$(tables "$source")"
    [ "$mismatch" -eq 0 ] || die "备份与源库不一致（${mismatch} 张表）。"
    info "已验证：备份恢复后与源库一致（${checked} 张表，表名与行数逐表比对）。"
}

# --------------------------------------------------------------------------------------
# commands
# --------------------------------------------------------------------------------------

cmd_backup() {
    local database="$BUSINESS_DATABASE" verify=no file
    while [ $# -gt 0 ]; do
        case "$1" in
            --database) database="$(option_value "$@")"; shift 2 ;;
            --verify) verify=yes; shift ;;
            *) usage; die "不认识的参数：$1" ;;
        esac
    done
    valid_identifier "$database" || die "数据库名只能由小写字母、数字和下划线组成，且不能以数字开头：${database}"

    step "备份 ${database}"
    file="$(write_backup "$database")"
    info "已写入 ${file#"$DATA_DIR"/}（$(du -h "$file" | cut -f1)，$(table_count "$database") 张表）"
    prune_backups "$database"

    if [ "$verify" = "yes" ]; then
        step "验证备份：恢复到 ${VERIFY_DATABASE}"
        # Created on first use, so an instance provisioned before this database
        # existed needs no extra step.
        sql -e "CREATE DATABASE IF NOT EXISTS \`$(quote_ident "$VERIFY_DATABASE")\` CHARACTER SET utf8mb4"
        restore_file "$file" "$VERIFY_DATABASE"
        compare_with_source "$database" "$VERIFY_DATABASE"
    else
        warn "没有验证这份备份。加 --verify 会把它恢复到 ${VERIFY_DATABASE} 并比对。"
    fi
}

cmd_restore() {
    local file="${1:-}" database='' force=no
    [ -n "$file" ] || { usage; die "restore 需要指定备份文件。"; }
    shift
    while [ $# -gt 0 ]; do
        case "$1" in
            --database) database="$(option_value "$@")"; shift 2 ;;
            --force) force=yes; shift ;;
            *) usage; die "不认识的参数：$1" ;;
        esac
    done
    [ -n "$database" ] || { usage; die "restore 需要用 --database 指定恢复到哪个库。"; }
    valid_identifier "$database" || die "数据库名只能由小写字母、数字和下划线组成，且不能以数字开头：${database}"
    [ -f "$file" ] || die "找不到备份文件：${file}"
    if [ "$database" = "$BUSINESS_DATABASE" ] && [ "$force" != "yes" ]; then
        die "恢复会用备份里的表覆盖业务库 ${BUSINESS_DATABASE} 里的同名表。确认后加 --force。"
    fi

    step "把 $(basename "$file") 恢复到 ${database}"
    restore_file "$file" "$database"
    info "完成：${database} 现在有 $(table_count "$database") 张表。"
}

# --------------------------------------------------------------------------------------
# main
# --------------------------------------------------------------------------------------

[ -n "$BASEDIR" ] || die "缺少 ESTUDY_MYSQL_BASEDIR。请运行 make setup。"
[ -n "$DATA_DIR" ] || die "缺少 ESTUDY_DATA_DIR。请运行 make setup。"
[ -f "$ADMIN_CNF" ] || die "找不到管理员配置文件。请先运行 make infra-up。"

case "${1:-}" in
    backup) shift; cmd_backup "$@" ;;
    restore) shift; cmd_restore "$@" ;;
    *) usage; die "用法：backup-db.sh backup [--database 库] [--verify] | restore <文件> --database 库 [--force]" ;;
esac
