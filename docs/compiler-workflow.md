# English Compiler 工作流与运维

从 `/compiler` 进入，使用原有登录和 `vocab:study:view` 权限。新建练习时选 CET-4、CET-6 或 Personal，再独立选难度和模式。右侧 Workflow Inspector 可查看当前等待点、编译次数、模型用量和保存时间。打开历史提交里的错题可创建独立练习分支，分支页提供返回原记录入口。

## 如何运行

沿用项目的 React、Monaco、Rust / Axum、Python / FastAPI 和 MySQL。Python 负责节点和路由，Rust 负责鉴权、选词、题池、判题和业务事务。Redis 继续限流。无需增加数据库服务。单元测试可用内存，运行服务使用 MySQL。

```mermaid
flowchart TD
  UI[浏览器 /compiler] -->|HTTPS 或本地 HTTP| R[Rust 认证与会话协调]
  R <-->|内部令牌| G[Python EnglishCompilerGraph]
  G <-->|AsyncMySaver| CP[(MySQL 检查点)]
  R <--> DB[(同一 MySQL 的词库与练习记录)]
  R -->|缓存与规则均不能处理| L[现有 Python 模型服务]
  G --> P[load_learning_profile]
  P --> V[select_vocabulary]
  V -->|需要新题| E[generate_exercise]
  V -->|队列有题或分支重做| C[validate_exercise]
  E --> C --> A[await_user_answer]
  A --> D[route_user_action]
  D -->|submit| B[compile_answer]
  B -->|passed| S[success_feedback]
  B -->|failed| F[diagnose_error]
  B -->|无法确定| U[needs_review]
  D -->|hint| H[generate_hint]
  D -->|reveal| O[reveal_solution]
  D -->|skip| K[skip]
  H & F & U & S & O & K --> W[persist_learning_record]
  W -->|提示、错误、待复核| A
  W -->|通过、查看、跳过| N[await_next_action]
  N --> D
  D -->|next 或 change_difficulty| T[adapt_difficulty] --> V
  D -->|finish 或 cancel| Y[session_summary] --> Z[END]
```

书写题、改错、重构和自由造句共享同一张图。题型差异由判题规则和结构化模型协议处理。独立子图暂时没有必要。系统根据提示、尝试和正确率建议难度，用户在下一题边界确认后才换题。更换难度出题失败且原题仍在时继续使用原队列。

### 状态和中断

| EnglishCompilerState 字段 | 更新约定 |
| --- | --- |
| user_id、session_id、graph_version、branch、profile | 身份、版本、分支标记和薄弱点摘要。线程 ID 由 Rust 独立生成 |
| vocabulary_level、difficulty、mode、target_words、exercise_queue、current_exercise、exercise_index | 只保留词、模式与题目引用。完整题目与标准答案由 Rust 按权限裁剪 |
| action_id、action_count、user_action、user_answer、style | 取最新命令，作答节点内只有一个 interrupt |
| attempt_count、hint_level、compile_status、diagnostics、feedback、result、outcome、suggested | 题目级覆盖更新，换题重置。批改结果写入后清空临时 result |
| completed_count、correct_count、error_records、session_status、session_summary | 计数显式更新，错误只保留最近 16 条，整组最多 200 次操作后仅允许结束或取消 |

使用 TypedDict 的默认覆盖语义，不对完整事件和答案历史做追加式合并。单次运行递归上限 32。Python 调用 `interrupt` 暂停，Rust 只把两个 human 等待点暴露给用户。选词、生成、判题和写入也以内部 service 中断请求 Rust 执行，浏览器不能提交内部结果。恢复使用 `Command(resume={interrupt_id: payload})`，以 `durability="sync"` 同步保存。等待期间没有模型请求或挂起的长期 HTTP 连接。前端刷新用原会话重新读取，未提交的编辑器草稿只在页面内存中。

### 一次提交的可靠性

- Rust 先校验归属、命令、参数和当前中断。会话租约 180 秒，操作日志对会话内的请求和中断分别设唯一约束。相同请求重放返回最新工作区，过期或并发的不同请求返回 409。每个新操作使用新 UUID，网络重试沿用原 UUID。
- 写入尝试与更新次数位于同一事务。已完成的出题检查点直接复用，遇到未完成操作可从上次持久化位置继续。进程异常退出时可能需等待租约过期。模型返回后、结果持久化前若进程崩溃，供应商仍可能收到重复推理请求。
- Time Travel 使用历史错误提交之前的 checkpoint，校验用户、会话和题目，将原题复制到独立线程。新分支重置答案、提示和次数。旧记录、原图进度、FSRS 排程都不会回滚。主线知识点统计排除分支。旧版及已清理检查点的错题直接复用原题，不重建旧图状态。分支仅重练这一题。
- 结果区分 independent、corrected、assisted、revealed、skipped、unfinished、failed 和 needs_review。待复核不写首次错误。读取真实词库、到期卡和历史错题，不将句子练习当成拼写复习成绩。现阶段没有自动改写 FSRS、自动升降难度或跨设备未提交草稿同步。

## API

沿用 Bearer 鉴权和现有响应外层，以下路径均相对 `/api/v1/compiler/sessions`。从响应的 `data.session`、`data.workflow.interrupt_id` 和 `data.workflow.wait.allowed` 取得下次请求所需值。客户端不能自选 thread_id。

| 方法和路径 | 用途 |
| --- | --- |
| POST / | 新建，request_id 作为新会话编号 |
| GET / | 最近工作区和最多 30 组历史 |
| GET /{id} | 读取本人会话、最近 80 次提交和公开等待状态 |
| POST /{id}/resume | submit、hint、reveal、skip、next、change_difficulty、finish、cancel，故障恢复用 recover |
| POST /{id}/branches | 从本人失败的 attempt_id 创建分支 |
| GET /{id}/events | SSE 仅输出节点名称和状态。短时轮询约 35 秒，最终以请求结果或 GET 为准 |

创建、提交和从错题建立分支的请求体依次如下。占位符替换为对应返回值或新 UUID。

```json
{"request_id":"<uuid-1>","settings":{"level":"cet4","difficulty":"easy","mode":"compile","source":"random","target":""}}
```

```json
{"request_id":"<uuid-2>","interrupt_id":"<interrupt_id>","action":"submit","answer":"My answer."}
```

```json
{"request_id":"<uuid-3>","attempt_id":"<failed_attempt_id>"}
```

切换难度时传 `difficulty`，改写提交可传 `style`。状态为 running、awaiting_answer、awaiting_next_action、completed、failed 或 cancelled。旧接口 `POST /api/v1/compiler` 兼容旧版练习，不能绕过新会话的中断校验。

## 部署和数据生命周期

1. 在 ai-service 执行 `uv sync --frozen`。锁定 LangGraph 1.3.4、langgraph-checkpoint 4.4.1、第三方 langgraph-checkpoint-mysql 3.0.0 和 asyncmy。参考 [中断文档](https://docs.langchain.com/oss/python/langgraph/interrupts)、[时间旅行文档](https://docs.langchain.com/oss/python/langgraph/use-time-travel)、[MySQL 适配器](https://github.com/tjni/langgraph-checkpoint-mysql)。
2. 根目录执行 `make migrate`，然后 `make dev`。AI 服务读取已有 ESTUDY_DATABASE__HOST、PORT、USER、PASSWORD、NAME（均带相同前缀）。两个服务必须指向同一数据库，测试时 Python 需显式指定 ESTUDY_DATABASE__NAME=estudy_test。使用应用账号访问表，建表由迁移账号完成。启动不调用 saver.setup()。
3. `20261217095000_compiler_workflow.sql` 新增 biz_compiler_flow、biz_compiler_action、题目结果列和用量归属列。`20261217110500_graph_mysql.sql` 建立 checkpoint_migrations、checkpoints、checkpoint_blobs、checkpoint_writes。升级适配器须审查上游迁移差异，先在测试库恢复旧线程。图版本当前为 1，版本不符时拒绝直接执行，需保留兼容图或先迁移状态。
4. 检查点可能含作答原文，应与业务库一起做访问控制、备份和恢复。建议每月在维护窗口停写后运行 `scripts/compiler-maintenance.sql`，默认预览。确认备份和预览后可在同一 MySQL 连接先执行 `SET @compiler_apply=1;` 再执行脚本。它清理已结束或取消超过 90 天的线程和过期的无题失败记录，保留业务历史、未完成练习与待创建分支依赖的快照。未安装自动定时任务。
5. 账号数据清除需先在系统中删除账号，然后在维护窗口为脚本同时设置 `@compiler_deleted_user` 为已删除用户 ID 和 `@compiler_apply=1`。脚本再次检查 deleted 状态，清理该用户的编译器记录、检查点和私有题，保留公共题池。备份另按部署方保留策略处理。
6. 独立计时迁移 `20261217115500_study_time.sql` 新增 biz_vocab_elapsed。单词学习每步上报当前词累计可见时长，事务只补差额，最终成绩继续走原 FSRS 流程。已丢失的旧时长无法可靠还原，未更改今日已学筛选。

## 费用和验证

优先查题池，缺题批量生成，复用提示、常见错误与本地答案规则。非标准表达按用户、题、版本、风格与答案缓存，待复核不缓存。等待、普通下一题、刷新、查看提示、重练原题和标准答案匹配无需调用模型。切换难度可能产生新题费用。模型只接收必要题目上下文。调用数按返回的用量记录和重试统计，超时未返回的调用和缺失的 token 无法准确计量，不能代替账单。

- `make lint`、`make test-backend`、`make test-web`，以及 `RUN_COMPILER_MYSQL_TESTS=1 make test-ai`。后者在 estudy_test 用两个独立连接池重新打开同一线程，最后只删除该测试线程。
- API 回归可在独立测试环境运行 `APP_ENV=test node scripts/test-compiler-workflow.mjs`。需要环境变量 COMPILER_TEST_TOKEN、8100 测试后端、指向同一测试库的 Python 服务及有例句的四级词库。使用 AI_LLM_PROVIDER=scripted 禁用真实推理，Compile 只用词典原句。会写入测试用户的练习历史。
- 浏览器验收覆盖桌面和手机宽度下的错题分支、提示、刷新、编译、跳过和结束。测试不包含真实付费模型的在线质量评估。

## 主要文件

| 范围 | 位置 |
| --- | --- |
| Python 图、服务生命周期、内部协议 | ai-service/app/compiler/workflow.py、app/main.py、app/config.py、app/api/internal.py、pyproject.toml、uv.lock |
| Rust 协调、题池、记录、接口文档 | backend/src/compiler/{flow,mod,pool,workspace}.rs、src/infra/ai.rs、src/routes/docs.rs、build.rs、Cargo.toml、Cargo.lock |
| React 和接口类型 | web/src/pages/compiler/{CompilerPage,Workflow}.tsx、types.ts、compiler.css、contracts/openapi.json、web/src/shared/api/schema.d.ts |
| 单词时长 | web/src/pages/vocab/SmartSession.tsx、web/src/shared/api/vocab.ts、backend/src/vocab/{elapsed,handler,mod,results}.rs |
| 回归和运维 | ai-service/tests/test_workflow.py、backend/tests/vocab_results.rs、scripts/test-compiler-workflow.mjs、scripts/compiler-maintenance.sql |
