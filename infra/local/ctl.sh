#!/usr/bin/env bash
# Manage the project-owned MySQL (127.0.0.1:3307) and Redis (127.0.0.1:6379).
#
# Usage: infra/local/ctl.sh {up|down|restart|status|logs} [all|mysql|redis]
#
# - MySQL reuses the binaries of an existing MySQL 8.0 installation
#   (ESTUDY_MYSQL_BASEDIR in .env) with its own data directory, config, socket
#   and port. A MySQL that is already on the machine is never touched.
# - Redis runs the build in ~/.local/redis-<version> (see scripts/install-redis.sh).
# - Rendered configs live in infra/local/.runtime/ (git-ignored) and always
#   reflect the values in .env, so `up` also applies a changed password.
set -euo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SELF_DIR/../.." && pwd)"
# shellcheck source=../../scripts/lib.sh
source "$REPO_ROOT/scripts/lib.sh"

ACTION="${1:-status}"
TARGET="${2:-all}"

case "$ACTION" in
    up | down | restart | status | logs) ;;
    *) die "用法：ctl.sh {up|down|restart|status|logs} [all|mysql|redis]" ;;
esac
case "$TARGET" in
    all | mysql | redis) ;;
    *) die "未知目标：${TARGET}（可选 all、mysql、redis）" ;;
esac

RUNTIME_DIR="$SELF_DIR/.runtime"
LOG_DIR="$(require_env ESTUDY_DATA_DIR)/log"

# Values consumed by the config templates. They are exported for render_template
# and never echoed.
export ESTUDY_DATA_DIR
ESTUDY_DATA_DIR="$(require_env ESTUDY_DATA_DIR)"
export MYSQL_BASEDIR MYSQL_PORT ESTUDY_MYSQL_ROOT_PASSWORD
MYSQL_BASEDIR="$(require_env ESTUDY_MYSQL_BASEDIR)"
MYSQL_PORT="$(dotenv_get ESTUDY_MYSQL_PORT)"
MYSQL_PORT="${MYSQL_PORT:-3307}"
ESTUDY_MYSQL_ROOT_PASSWORD="$(require_env ESTUDY_MYSQL_ROOT_PASSWORD)"
export ESTUDY_DATABASE__PASSWORD ESTUDY_MIGRATION__PASSWORD
ESTUDY_DATABASE__PASSWORD="$(require_env ESTUDY_DATABASE__PASSWORD)"
ESTUDY_MIGRATION__PASSWORD="$(require_env ESTUDY_MIGRATION__PASSWORD)"
export REDIS_PORT ESTUDY_REDIS__PASSWORD
REDIS_PORT="$(dotenv_get ESTUDY_REDIS__PORT)"
REDIS_PORT="${REDIS_PORT:-6379}"
ESTUDY_REDIS__PASSWORD="$(require_env ESTUDY_REDIS__PASSWORD)"

MYSQLD="$MYSQL_BASEDIR/bin/mysqld"
MYSQL="$MYSQL_BASEDIR/bin/mysql"
MYSQLADMIN="$MYSQL_BASEDIR/bin/mysqladmin"
MYSQL_PIDFILE="$ESTUDY_DATA_DIR/mysql.pid"
MYSQL_ADMIN_CNF="$RUNTIME_DIR/mysql-admin.cnf"
REDIS_PIDFILE="$ESTUDY_DATA_DIR/redis/redis.pid"

# Redis is installed under ~/.local by scripts/install-redis.sh, which is not on
# every shell's PATH. Without this lookup a healthy Redis would be reported as down.
find_redis_bin() { # find_redis_bin <name>
    local name="$1" candidate
    candidate="$(command -v "$name" || true)"
    if [ -z "$candidate" ]; then
        for candidate in "$HOME/.local/bin/$name" "$HOME"/.local/redis-*/bin/"$name"; do
            [ -x "$candidate" ] && break
            candidate=""
        done
    fi
    printf '%s\n' "$candidate"
}

REDIS_SERVER="$(find_redis_bin redis-server)"
REDIS_CLI="$(find_redis_bin redis-cli)"

# --------------------------------------------------------------------------------------
# helpers
# --------------------------------------------------------------------------------------
pid_alive() { [ -f "$1" ] && kill -0 "$(cat "$1" 2>/dev/null)" 2>/dev/null; }

assert_port_free_for_us() {
    # assert_port_free_for_us <port> <pidfile> <label>
    local port="$1" pidfile="$2" label="$3" owner pid
    if port_in_use "$port"; then
        pid="$(cat "$pidfile" 2>/dev/null || true)"
        owner="$(port_owner "$port")"
        if [ -n "$pid" ] && [ "$owner" = "${owner%%:*}:$pid" ]; then
            return 0
        fi
        die "端口 $port 已被 $owner 占用，无法启动 ${label}。请先停掉占用它的进程。"
    fi
}

# --------------------------------------------------------------------------------------
# MySQL
# --------------------------------------------------------------------------------------
write_mysql_admin_cnf() {
    # write_mysql_admin_cnf <with-password:yes|no>
    umask 077
    {
        printf '[client]\nuser=root\nhost=127.0.0.1\nport=%s\nsocket=%s\n' "$MYSQL_PORT" "$ESTUDY_DATA_DIR/mysql.sock"
        [ "$1" = "yes" ] && printf 'password=%s\n' "$ESTUDY_MYSQL_ROOT_PASSWORD"
        return 0
    } > "$MYSQL_ADMIN_CNF"
}

mysql_responds() { "$MYSQLADMIN" --defaults-extra-file="$MYSQL_ADMIN_CNF" ping >/dev/null 2>&1; }

mysql_ready_or_died() {
    # Used as the wait condition right after a start: fail fast instead of
    # waiting out the whole timeout when mysqld exits at once.
    kill -0 "$MYSQL_PID" 2>/dev/null || die "MySQL 启动即退出，详见 $LOG_DIR/mysql.log 与 $LOG_DIR/mysql-stdout.log"
    mysql_responds
}

mysql_provision() {
    local sql="$RUNTIME_DIR/provision.sql"
    umask 077
    render_template "$SELF_DIR/mysql/01-provision.sql" "$sql"
    if ! "$MYSQL" --defaults-extra-file="$MYSQL_ADMIN_CNF" < "$sql"; then
        rm -f "$sql"
        die "设置 MySQL 的库和账号失败。如果改过 .env 里的 ESTUDY_MYSQL_ROOT_PASSWORD：实例只在首次初始化时接受它，请改回原值。详见 $LOG_DIR/mysql.log"
    fi
    rm -f "$sql"
}

mysql_initialize() {
    step "首次运行：初始化 MySQL 数据目录"
    mkdir -p "$ESTUDY_DATA_DIR/mysql" "$LOG_DIR"
    # --initialize-insecure creates root with an empty password. mysql_up sets
    # the real password a few lines later, before the instance is used.
    "$MYSQLD" --no-defaults --initialize-insecure \
        --basedir="$MYSQL_BASEDIR" \
        --datadir="$ESTUDY_DATA_DIR/mysql" \
        --log-error="$LOG_DIR/mysql.log"
}

# "Provisioned" means the databases and accounts exist and root has the
# password from .env. The marker is what distinguishes a fresh data directory
# from one that was initialized but interrupted before provisioning finished.
mysql_provisioned() { [ -f "$ESTUDY_DATA_DIR/mysql-provisioned" ]; }

mysql_up() {
    mkdir -p "$ESTUDY_DATA_DIR/mysql-tmp" "$ESTUDY_DATA_DIR/mysql-binlog" "$LOG_DIR" "$RUNTIME_DIR"
    render_template "$SELF_DIR/mysql/my.cnf.tmpl" "$RUNTIME_DIR/mysql.cnf"

    if mysql_provisioned; then write_mysql_admin_cnf yes; else write_mysql_admin_cnf no; fi

    if [ ! -d "$ESTUDY_DATA_DIR/mysql/mysql" ]; then
        mysql_initialize
    fi

    if ! mysql_responds; then
        assert_port_free_for_us "$MYSQL_PORT" "$MYSQL_PIDFILE" "MySQL"
        step "启动 MySQL（127.0.0.1:${MYSQL_PORT}）"
        nohup "$MYSQLD" --defaults-file="$RUNTIME_DIR/mysql.cnf" > "$LOG_DIR/mysql-stdout.log" 2>&1 &
        MYSQL_PID=$!
        wait_for "MySQL 启动" 60 mysql_ready_or_died
    fi

    mysql_provision
    touch "$ESTUDY_DATA_DIR/mysql-provisioned"
    write_mysql_admin_cnf yes
    info "MySQL 就绪（127.0.0.1:${MYSQL_PORT}）"
}

mysql_down() {
    if mysql_responds; then
        step "停止 MySQL"
        "$MYSQLADMIN" --defaults-extra-file="$MYSQL_ADMIN_CNF" shutdown >/dev/null 2>&1 || kill -TERM "$(cat "$MYSQL_PIDFILE")" 2>/dev/null || true
        wait_for "MySQL 停止" 60 test ! -f "$MYSQL_PIDFILE"
        info "MySQL 已停止"
    else
        info "MySQL 没有在运行"
    fi
}

mysql_status() {
    if mysql_responds; then
        info "MySQL   运行中（127.0.0.1:${MYSQL_PORT}，pid $(cat "$MYSQL_PIDFILE" 2>/dev/null || echo '?')）"
    else
        warn "MySQL   未运行"
    fi
}

# --------------------------------------------------------------------------------------
# Redis
# --------------------------------------------------------------------------------------
redis_responds() {
    [ -n "$REDIS_CLI" ] && REDISCLI_AUTH="$ESTUDY_REDIS__PASSWORD" "$REDIS_CLI" -h 127.0.0.1 -p "$REDIS_PORT" ping 2>/dev/null | grep -q PONG
}

redis_ready_or_died() {
    kill -0 "$REDIS_PID" 2>/dev/null || die "Redis 启动即退出，详见 $LOG_DIR/redis.log"
    redis_responds
}

redis_up() {
    [ -n "$REDIS_SERVER" ] && [ -n "$REDIS_CLI" ] || die "找不到 redis-server。请运行 scripts/install-redis.sh。"
    mkdir -p "$ESTUDY_DATA_DIR/redis" "$LOG_DIR" "$RUNTIME_DIR"
    umask 077
    render_template "$SELF_DIR/redis/redis.conf.tmpl" "$RUNTIME_DIR/redis.conf"

    if redis_responds; then
        info "Redis 已在运行。如修改了密码或端口，请执行 infra/local/ctl.sh restart redis 使其生效"
        return 0
    fi
    if pid_alive "$REDIS_PIDFILE"; then
        # Our own process is alive but rejects the password from .env.
        die "Redis 进程在运行，但不接受 .env 里的 ESTUDY_REDIS__PASSWORD。执行 infra/local/ctl.sh restart redis。"
    fi

    assert_port_free_for_us "$REDIS_PORT" "$REDIS_PIDFILE" "Redis"
    step "启动 Redis（127.0.0.1:${REDIS_PORT}）"
    nohup "$REDIS_SERVER" "$RUNTIME_DIR/redis.conf" > /dev/null 2>&1 &
    REDIS_PID=$!
    wait_for "Redis 启动" 30 redis_ready_or_died
    info "Redis 就绪（127.0.0.1:${REDIS_PORT}）"
}

redis_down() {
    if pid_alive "$REDIS_PIDFILE"; then
        step "停止 Redis"
        # A plain `shutdown` flushes the append-only file before exiting.
        REDISCLI_AUTH="$ESTUDY_REDIS__PASSWORD" "$REDIS_CLI" -h 127.0.0.1 -p "$REDIS_PORT" shutdown >/dev/null 2>&1 || kill -TERM "$(cat "$REDIS_PIDFILE")" 2>/dev/null || true
        wait_for "Redis 停止" 30 test ! -f "$REDIS_PIDFILE"
        info "Redis 已停止"
    else
        info "Redis 没有在运行"
    fi
}

redis_status() {
    if redis_responds; then
        info "Redis   运行中（127.0.0.1:${REDIS_PORT}，pid $(cat "$REDIS_PIDFILE" 2>/dev/null || echo '?')）"
    else
        warn "Redis   未运行"
    fi
}

# --------------------------------------------------------------------------------------
# dispatch
# --------------------------------------------------------------------------------------
mkdir -p "$RUNTIME_DIR"
chmod 700 "$RUNTIME_DIR"

run_for() { # run_for <target-filter> <function>
    local filter="$1" fn="$2"
    if [ "$TARGET" = "all" ] || [ "$TARGET" = "$filter" ]; then "$fn"; fi
}

case "$ACTION" in
    up)
        run_for mysql mysql_up
        run_for redis redis_up
        ;;
    down)
        run_for redis redis_down
        run_for mysql mysql_down
        ;;
    restart)
        run_for redis redis_down
        run_for mysql mysql_down
        run_for mysql mysql_up
        run_for redis redis_up
        ;;
    status)
        run_for mysql mysql_status
        run_for redis redis_status
        ;;
    logs)
        files=()
        if [ "$TARGET" = "all" ] || [ "$TARGET" = "mysql" ]; then files+=("$LOG_DIR/mysql.log"); fi
        if [ "$TARGET" = "all" ] || [ "$TARGET" = "redis" ]; then files+=("$LOG_DIR/redis.log"); fi
        for f in "${files[@]}"; do [ -f "$f" ] || die "还没有日志文件：$f"; done
        tail -n 100 -f "${files[@]}"
        ;;
esac
