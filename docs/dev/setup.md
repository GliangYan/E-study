# 安装指南

从一台干净的 Mac 到 `make dev` 能跑起来，以及日常会遇到的问题。

- 适用系统：macOS（Apple Silicon 或 Intel）。
- 不修改你的 shell 配置文件，不动你原有的 MySQL、Redis 和系统设置。
- 调试前可先运行 `make check`，检查工具和端口。

## 1. `make setup` 做了什么

```bash
make setup
```

按顺序做五件事，**可以随时重复运行**（不会重新生成已有的密钥，不动已有数据）：

1. 从 `.env.example` 生成 `.env`，只补缺失的项；密钥类的值用随机串填入。文件权限 600。
2. 如果找不到 `redis-server`，下载 Redis 源码、校验、编译，装到 `~/.local/redis-<版本>/`。
3. 检查工具、配置和端口（等同 `make check`），缺什么直接报出来。
4. 启动本机的 MySQL 和 Redis（等同 `make infra-up`），首次运行时建库、建账号。
5. 安装三个服务的依赖（前端按锁文件 `npm ci`）并执行数据库迁移。

它假设下面第 3 节里的工具已经装好。

## 2. 前置条件

```bash
xcode-select --install     # 提供 git、make、clang 等；Redis 要在本机编译
```

## 3. 安装工具

### 3.1 目录约定

所有工具都装在家目录下，不碰系统目录，也不需要 sudo：

| 工具 | 安装位置 |
| --- | --- |
| Rust | `~/.cargo`、`~/.rustup` |
| uv | `~/.local/uv` |
| Node.js | `~/.local/node-v<版本>` |
| Redis | `~/.local/redis-<版本>` |
| MySQL（已有安装，不另装） | 例如 `~/.local/mysql-8.0.26` |
| 项目的数据、日志、备份 | `~/.local/var/estudy` |

所有命令都链接到 `~/.local/bin`。如果你自己的终端里 `node`、`cargo` 找不到，把这一行加进 `~/.zshrc`（由你手动加，项目的脚本不会替你改）：

```bash
export PATH="$HOME/.local/bin:$PATH"
```

项目里的脚本和 `make` 不依赖这一行：它们自己会到 `~/.local/bin`、`~/.cargo/bin` 里找。

### 3.2 网络：什么时候需要代理

如果能正常访问 GitHub、PyPI 和相关软件源，可以跳过本节。

需要时，**只在当前命令上加代理变量**，不改系统设置：

```bash
https_proxy=http://127.0.0.1:8080 http_proxy=http://127.0.0.1:8080 <命令>
```

请把示例端口换成你的代理端口。

### 3.3 Rust

```bash
export RUSTUP_DIST_SERVER=https://rsproxy.cn RUSTUP_UPDATE_ROOT=https://rsproxy.cn/rustup
curl --proto '=https' --tlsv1.2 -sSf https://rsproxy.cn/rustup-init.sh | sh -s -- -y --no-modify-path
for t in cargo rustc rustup cargo-clippy cargo-fmt rustfmt clippy-driver; do
    ln -sf "$HOME/.cargo/bin/$t" "$HOME/.local/bin/$t"
done
cargo --version      # 已在 1.100.1 上验证
```

`--no-modify-path` 表示不改动 shell 配置文件，所以下面手工建链接。

为降低编译时的内存占用，项目已经默认限制为 4 个任务（`CARGO_BUILD_JOBS`），内存宽裕时在环境变量里改。

### 3.4 uv（管理 Python 与依赖）

```bash
https_proxy=http://127.0.0.1:8080 http_proxy=http://127.0.0.1:8080 \
    curl -LsSf https://astral.sh/uv/install.sh \
    | env UV_INSTALL_DIR="$HOME/.local/uv" UV_NO_MODIFY_PATH=1 sh
ln -sf "$HOME/.local/uv/uv" "$HOME/.local/bin/uv"
ln -sf "$HOME/.local/uv/uvx" "$HOME/.local/bin/uvx"
uv --version         # 已在 0.13.14 上验证
```

Python 3.12 本身不用单独装：`make setup` 时 uv 会自动下载。

### 3.5 Node.js

需要 Node.js 24 或更高，已在 24.18.1 上验证。从 [nodejs.org](https://nodejs.org/en/download) 下载 macOS 版的 tar 包，**先核对 SHASUMS256.txt 再解压**：

```bash
mkdir -p ~/.local/node-v24.18.1
tar -xJf node-v24.18.1-darwin-arm64.tar.xz -C ~/.local/node-v24.18.1 --strip-components=1
for t in node npm npx; do ln -sf "$HOME/.local/node-v24.18.1/bin/$t" "$HOME/.local/bin/$t"; done
node --version
```

Intel 芯片把文件名里的 `arm64` 换成 `x64`。

### 3.6 MySQL 程序

项目**不安装 MySQL**，而是复用本机已有的 MySQL 8.0 程序文件，用自己的数据目录和端口（见第 5 节）。已在 8.0.26 上验证，其他 8.0 小版本应当可用，其余版本没有验证过。

生成 `.env` 时会自动在这几个位置找 `mysqld`：`~/.local/mysql-*`、`/usr/local/mysql`、`/opt/homebrew/bin`、`/opt/homebrew/opt/mysql*`。都不在那里的话，在 `.env` 里手动填 `ESTUDY_MYSQL_BASEDIR`。

### 3.7 Redis

不用手工装。`make setup` 发现找不到 `redis-server` 时会调用 `scripts/install-redis.sh`：从 GitHub 下载指定版本的源码，核对 sha256，在本机编译，只构建 `redis-server` 和 `redis-cli` 两个程序。下载走 GitHub，慢的话给 `make setup` 加上第 3.2 节的代理变量。

## 4. 第一次启动

```bash
make check     # 可选：确认一切就绪
make dev
```

看到“全部就绪”后打开 http://127.0.0.1:5173 ，注册学习账号并登录。按 Ctrl+C 一次停掉三个服务。

**扩展词库（可选）**

后端首次启动会安装随仓库提供的 CET-4 · Type Words。若要增加六级、雅思等九本 ECDICT 词典，在仓库根目录运行以下命令。

```bash
make fetch-ecdict    # 下载 ecdict.csv（66 MB）到数据目录，不进仓库；访问 GitHub 慢就带上第 3.2 节的代理变量
make import-ecdict   # 导入 15,279 个词，建出九本内置词典；可以重复执行
```

下载与导入相互独立。已有 CSV 时可以直接运行 `make import-ecdict FILE=/path/to/ecdict.csv`。

后端的接口文档在 http://127.0.0.1:8000/api/docs/ ：按模块分组列出全部接口，展开一个接口点"Try it out"就能直接发请求。看文档不需要登录，但接口本身照常要——点右上角的 Authorize 填入登录拿到的访问令牌。生产环境默认不提供它（配置项 `[server] docs_enabled`）。

**第一次登录。** 后端第一次启动时用户表是空的，它会自动创建管理员 `admin`。初始密码在 `.env` 里 `ESTUDY_AUTH__ADMIN_INITIAL_PASSWORD` 这一行（`make setup` 生成的随机值；这个文件不进 git，也不要贴到别处）。第一次登录必须改密码，改完之前除了"我是谁""登出""改密码"，别的接口都是 403。登录页面在 http://127.0.0.1:5173 ；也可以在接口文档里对 `POST /api/v1/auth/login` 点 "Try it out"，把拿到的访问令牌填进 Authorize。

`make dev` 会先检查再启动：`.env`、依赖、三个端口。端口被占时它会**拒绝启动并告诉你该结束哪个进程**，而不是悄悄换一个端口。

## 5. MySQL：3306 与 3307 的区别

| | 你原有的 MySQL | 项目的 MySQL |
| --- | --- | --- |
| 端口 | 3306 | **3307** |
| 程序 | 同一套程序文件 | 同一套程序文件 |
| 数据 | 你自己的数据库 | `~/.local/var/estudy/mysql`，与你的数据完全分开 |
| 管理密码 | 你自己的 | `.env` 里的 `ESTUDY_MYSQL_ROOT_PASSWORD` |
| 启停 | 你自己管理 | `make infra-up` / `make infra-down` |

项目里没有任何脚本会连接 3306。两边的 root 密码互不相干，项目也不需要知道你原来那个。

项目实例里的库和账号：

| 库 | 用途 |
| --- | --- |
| `estudy` | 业务库 |
| `estudy_test` | 自动化测试用 |
| `estudy_sandbox` | 测试里随意建表、删表用 |
| `estudy_backupcheck` | 只用来验证备份，内容由 `make backup-db` 覆盖 |

| 账号 | 权限 |
| --- | --- |
| `estudy_app` | 后端运行时用。在 `estudy`、`estudy_test` 上只能增删改查，**不能改表结构**（有测试保证这一点） |
| `estudy_ddl` | 只在 `make migrate` 时用，能改表结构 |
| `root` | 只用于本机实例的初始化和备份，运行时不用 |

要进数据库看数据，推荐用管理员配置文件，不用手敲密码，密码也不会出现在进程列表里：

```bash
~/.local/mysql-8.0.26/bin/mysql --defaults-extra-file=infra/local/.runtime/mysql-admin.cnf estudy
```

## 6. Redis

- 地址 `127.0.0.1:6379`，只监听本机，**必须带密码**（`.env` 里的 `ESTUDY_REDIS__PASSWORD`）。
- 开了 AOF 持久化，内存上限 512 MB，数据在 `~/.local/var/estudy/redis`。
- 状态和日志：`make infra-status`、`make infra-logs`。

## 7. `.env` 与环境变量

- `.env` 不进 git。模板是 `.env.example`，里面不允许出现真实密钥。
- 模板里新增了一个键之后，运行 `scripts/render-env.sh`（或 `make setup`）会把它补进你已有的 `.env`，已有的值不会被改。
- 三种命名：

| 前缀 | 谁读 | 例子 |
| --- | --- | --- |
| `ESTUDY_节名__字段名` | Rust 后端 | `ESTUDY_DATABASE__PASSWORD` |
| `AI_字段名` | Python AI 服务 | `AI_LLM_MODEL` |
| `VITE_` | 前端构建期 | `VITE_BACKEND_ORIGIN`（放 `web/.env.local`，可不设） |

首次启动后，Rust 和 Python 共用 `ESTUDY_DATABASE__*` 数据库配置。开发脚本使用 `ESTUDY_MYSQL_BASEDIR` 指定 MySQL 程序目录，使用 `ESTUDY_DATA_DIR` 指定数据目录。连接项目自带的本机实例时，Python 会优先使用该目录下的 `mysql.sock`。

- 后端和 AI 服务启动时会自检配置：缺项、密钥太短或是占位值，就拒绝启动，并**一次列出全部问题**。
- 本地开发时两个服务的日志都是人眼可读的格式；要换成一行一条的 JSON，把 `ESTUDY_LOG__FORMAT` 和 `AI_LOG_FORMAT` 改成 `json`。

## 8. 备份与恢复

```bash
make backup-db
```

做的事：把 `estudy` 库做一份一致性快照（不锁表），写到 `~/.local/var/estudy/backups/estudy-<UTC时间>.sql.gz`（只有你能读）；**然后把这份备份恢复到 `estudy_backupcheck`，逐表比对表名和行数**，对不上就报错。没有恢复验证过的备份不算备份。每个库只保留最近 30 份。

恢复：

```bash
make restore-db FILE=/path/to/backup.sql.gz DATABASE=estudy_backupcheck
```

恢复到业务库 `estudy` 必须再加 `FORCE=--force`。注意：MySQL 无法回滚建表语句，一次中途失败的恢复会留下"恢复了一半"的表。没把握时先恢复到一个空库里看看。

## 9. 日常流程

```bash
make dev                      # 开发。改了 Rust 或 Python 代码要重新运行；前端会自动热更新
make test && make lint        # 提交前
make fmt                      # 自动格式化
make new-migration NAME=add_users_table    # 新建迁移文件，然后 make migrate
make import-ecdict            # 单词学习的词库：ECDICT 更新了就重新导一次（见第 4 节）
make build                    # 前端生产包，输出到 web/dist/
```

## 10. 常见问题

**`make dev` 说端口被占用。**
多半是上一次的服务没有退出。提示里已经给出了进程号：`kill <进程号>` 后重来。`make check` 能看到每个端口是谁在用。

**后端启动失败，列出了一串配置问题。**
那是配置自检在起作用。按提示改 `.env`，注意它列出的是**全部**问题，不用改一个试一次。

**页面显示"后端连接异常"。**
看 `make dev` 的输出：多半是后端没起来或者已经退出。终端里出现 `http proxy error … ECONNREFUSED` 就表示后端没在 8000 端口上。

**提示"有迁移还没执行"。**
运行 `make migrate`。

**`node`、`cargo`、`uv` 命令找不到。**
见第 3.1 节，把 `~/.local/bin` 加进 PATH。`make` 开头的命令和 `infra/local/ctl.sh` 不受影响。

**`npm ci` 很慢。**
给 `make setup` 加代理变量（第 3.2 节）。首次安装需要下载依赖，之后可复用本地缓存。

**编译 Rust 时机器很卡。**
默认已经限制为 4 个并行任务。仍然卡的话：`CARGO_BUILD_JOBS=2 make dev`。

**没有模型密钥也能用吗？**
可以。登录后进入词典库，选择 CET-4 · Type Words，或者进入单词复习，试用示例词。情景对话提供内置演示。自定义场景生成和开放式批改需要配置模型。

**想彻底重来。**
`make clean` 只删构建产物，不删数据。`~/.local/var/estudy` 里是 MySQL 数据、Redis 数据和备份，**删掉就找不回来**，操作前请先运行 `make backup-db`，将可用备份复制到数据目录以外，再运行 `make infra-down`。

## 11. 安全上的几条规矩

- 不要把 shell 配置文件（如 `~/.zshrc`）的内容打印出来或贴进对话，里面可能有明文密钥。
- 密钥只放 `.env`，绝不写进代码、文档、提交记录或日志。
- 安装任何工具都不修改你的 shell 配置文件和系统设置；需要代理时只在单条命令上加变量。
