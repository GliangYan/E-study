# E study —— 日常命令的统一入口。直接运行 make 可以看到全部命令。
#
# 约定：脚本都放在 scripts/ 与 infra/local/ 下，Makefile 只负责转发，
# 这样命令在 IDE 或终端里都可以单独执行。

SHELL := /bin/bash
.DEFAULT_GOAL := help
# 工具装在家目录下，不一定在终端的 PATH 里，所以在这里补上。
# 注意：只有一条裸命令的配方（如 `@cargo test …`）是 make 直接执行的，查找命令时用的是
# 启动 make 的那个终端的 PATH，这里补的目录对它不起作用。这样的配方要写成 `@exec 命令 …`，
# 让它经过 shell（migrate、openapi、test-backend、lint-backend、fmt-backend、dev-backend 都是这样）。
export PATH := $(HOME)/.local/bin:$(HOME)/.cargo/bin:$(PATH)
# Limit parallel Rust builds to keep memory usage manageable.
# Set CARGO_BUILD_JOBS in the environment or on the command line to change it.
export CARGO_BUILD_JOBS ?= 4

.PHONY: help check setup \
        infra-up infra-down infra-restart infra-status infra-logs \
        migrate new-migration backup-db restore-db fetch-ecdict import-ecdict \
        dev dev-backend dev-ai dev-web \
        ai-key \
        test test-backend test-ai test-web \
        lint lint-backend lint-ai lint-web check-tracked \
        fmt fmt-backend fmt-ai fmt-web \
        build clean

help: ## 显示全部可用命令
	@printf '\nE study 常用命令\n\n'
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-16s\033[0m %s\n", $$1, $$2}'
	@printf '\n'

# ---- 环境 ------------------------------------------------------------------------

check: ## 检查工具、配置和端口是否就绪
	@./scripts/check-env.sh

setup: ## 首次准备：生成 .env、安装 Redis、初始化 MySQL、装依赖、迁移数据库
	@./scripts/bootstrap.sh

infra-up: ## 启动本机的 MySQL（3307）和 Redis（6379）
	@infra/local/ctl.sh up

infra-down: ## 停止本机的 MySQL 和 Redis
	@infra/local/ctl.sh down

infra-restart: ## 重启本机的 MySQL 和 Redis
	@infra/local/ctl.sh restart

infra-status: ## 查看本机 MySQL 和 Redis 的状态
	@infra/local/ctl.sh status

infra-logs: ## 跟随查看 MySQL 和 Redis 的日志
	@infra/local/ctl.sh logs

# ---- 数据库 ----------------------------------------------------------------------

backup-db: ## 备份业务库 estudy，并恢复到专用库验证这份备份可用
	@./scripts/backup-db.sh backup --verify

restore-db: ## 把备份恢复到指定库：make restore-db FILE=<备份文件> DATABASE=estudy_sandbox FORCE=--force
	@test -n "$(FILE)" || { echo "用法：make restore-db FILE=<备份文件> DATABASE=<目标库> [FORCE=--force]"; exit 1; }
	@test -n "$(DATABASE)" || { echo "用法：make restore-db FILE=<备份文件> DATABASE=<目标库> [FORCE=--force]"; exit 1; }
	@./scripts/backup-db.sh restore "$(FILE)" --database "$(DATABASE)" $(FORCE)

migrate: ## 执行数据库迁移（业务库 estudy 和测试库 estudy_test）
	@exec cargo build --quiet --manifest-path backend/Cargo.toml
	@backend/target/debug/estudy-backend migrate
	@backend/target/debug/estudy-backend migrate --database estudy_test

new-migration: ## 新建迁移文件：make new-migration NAME=add_users_table
	@./scripts/new-migration.sh $(NAME)

openapi: ## 把接口文档写成快照 contracts/openapi.json（改了接口之后运行，再运行 cd web && npm run gen:api）
	@exec cargo build --quiet --manifest-path backend/Cargo.toml
	@backend/target/debug/estudy-backend openapi > contracts/openapi.json
	@echo "contracts/openapi.json 已更新。前端的类型要跟着重新生成：cd web && npm run gen:api"

clean-test-data: ## 清空测试库 estudy_test 里的用户、角色关联和日志（测试中途失败留下残留时用；测试运行时不要执行）
	@./scripts/clean-test-data.sh

fetch-ecdict: ## 下载 ECDICT 词库 ecdict.csv（66 MB，放在数据目录里，不进仓库；访问 GitHub 慢就设 https_proxy）
	@exec ./scripts/fetch-ecdict.sh

import-ecdict: ## 把 ECDICT 导入词库并重建九本内置词典，可以重复执行（先 make migrate）。FILE=<ecdict.csv 的路径> DATABASE=<库名>，默认是数据目录里的那份和业务库
	@exec cargo build --quiet --manifest-path backend/Cargo.toml
	@backend/target/debug/estudy-backend import-ecdict --file "$(or $(FILE),$(HOME)/.local/var/estudy/imports/ecdict/ecdict.csv)" $(if $(DATABASE),--database $(DATABASE),)

# ---- 测试与静态检查 ---------------------------------------------------------------

test: test-backend test-ai test-web ## 三个服务的全部测试
lint: lint-backend lint-ai lint-web check-tracked ## 三个服务的静态检查与格式检查，外加“没有源文件被挡在 git 外面”
fmt: fmt-backend fmt-ai fmt-web ## 三个服务的自动格式化


test-backend: ## 后端：全部测试（需要本机 MySQL 和 Redis 在运行）
	@exec cargo test --manifest-path backend/Cargo.toml

lint-backend: ## 后端：clippy 和格式检查
	@exec cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings
	@exec cargo fmt --manifest-path backend/Cargo.toml -- --check

fmt-backend: ## 后端：自动格式化
	@exec cargo fmt --manifest-path backend/Cargo.toml

test-ai: ## AI 服务：全部测试
	@cd ai-service && uv run --no-sync pytest

lint-ai: ## AI 服务：ruff 与 mypy 严格模式
	@cd ai-service && uv run --no-sync ruff check . && uv run --no-sync ruff format --check . && uv run --no-sync mypy app

fmt-ai: ## AI 服务：自动格式化并修复可修复的检查项
	@cd ai-service && uv run --no-sync ruff format . && uv run --no-sync ruff check --fix .

test-web: ## 前端：全部测试
	@cd web && npm run test

lint-web: ## 前端：oxlint（类型感知）、类型检查和格式检查
	@cd web && npm run typecheck && npm run lint

fmt-web: ## 前端：自动格式化并修复可修复的检查项
	@cd web && npm run format && npm run lint:fix

check-tracked: ## 检查没有源文件被 .gitignore 挡在 git 外面（磁盘上有、仓库里没有）
	@./scripts/check-tracked.sh

# ---- 开发 ------------------------------------------------------------------------

dev-backend: ## 只启动 Rust 后端（http://127.0.0.1:8000）
	@exec cargo run --quiet --manifest-path backend/Cargo.toml

dev-ai: ## 只启动 Python AI 服务（http://127.0.0.1:8001，仅本机可访问）
	@cd ai-service && uv run --no-sync python -m app.main

dev: ## 一条命令启动后端、AI 服务和前端（Ctrl+C 停止全部）
	@./scripts/dev.sh

dev-web: ## 只启动前端开发服务器（http://127.0.0.1:5173）
	@cd web && npm run dev

ai-key: ## 把阿里云百炼的 API Key 写进 .env（读入时不回显）
	@./scripts/set-ai-key.sh

ai-smoke: ## 验证运行中的 AI 服务；真实模型需加 LIVE=1（会计费）
	@cd ai-service && uv run --no-sync python -m scripts.smoke $(if $(filter 1,$(LIVE)),--live,)

# ---- 构建 ------------------------------------------------------------------------

build: ## 构建前端的生产包（输出到 web/dist/）
	@cd web && npm run build

# ---- 维护 ------------------------------------------------------------------------

clean: ## 删除三个服务的构建产物
	@rm -rf backend/target web/dist web/node_modules/.vite ai-service/.mypy_cache ai-service/.pytest_cache ai-service/.ruff_cache
	@echo "clean done"
