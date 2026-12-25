# 英语编译器 · English Compiler

打开 `/compiler`。使用已有 `vocab:study:view` 权限。先选等级、难度、题源与模式，再点「开始练习」或「新建练习」。切换设置不触发生成，当前练习会保留到新一组成功创建。按 Ctrl / Command + Enter 提交。未提交的草稿只保留在当前工作区内存里。

新练习使用 [LangGraph 工作流与 MySQL 持久化](compiler-workflow.md)，含节点图、错题分支、接口示例、迁移和清理说明。

## 工作区

| 模式 | 操作 | 本地判断 |
| --- | --- | --- |
| Compile | 在完整题干中替换一个或多个 `___`，也可点备选词 | 检查已知答案组合和已知错误，保留大小写、标点和词形 |
| Debug | 自己先改病句，提交后从 Problems 定位原文 | 对照原题错误或已验证的参考修复。Quick Fix 明确应用整句参考答案，会计入查看答案 |
| Refactor | 输入自己的英语或使用给定句子，选择风格 | 相同输入及风格可复用本用户已有改写。指定目标词须属于所选词库 |
| Unit Test | 按清单自由造句 | 本地查整词和词典屈折变化，未命中时交模型判断其他可能词形。语义和复杂语法按项检查 |

右侧提供三级提示、词义与系统发音。填空题答对或主动查看答案后才显示词条。点击错误可定位，定位依据为唯一匹配的原文片段和 UTF-16 偏移量。没有可靠定位时仅显示文本。可拖动分隔线，双击还原。手机用工具栏切换列表与提示。设置里可调整字号、切换浅色工作区和开启 Auto Difficulty 建议。项目默认沿用深空主题。

## 配置与启动

在已完成基础环境配置的仓库，运行 `cd web && npm ci` 安装锁定依赖。在根目录执行 `make migrate` 后启动 `make dev`。现有开发服务需要重启 Rust 与 Python 才能装入新接口。首次启动会自动安装 Type Words 四级词库。六级需要按[安装指南](dev/setup.md)导入 ECDICT。没有内置词时提示空状态。

沿用仓库根目录中未纳入版本控制的 `.env`。不要把密钥写入 Vite 变量。使用 `make ai-key` 可录入现有百炼密钥，也可按项目文档配置兼容服务。

| 变量 | 作用 |
| --- | --- |
| AI_LLM_PROVIDER | openai 表示兼容 Chat Completions 的服务，ollama 使用兼容模式。scripted 不提供编译器模拟题 |
| AI_LLM_BASE_URL、AI_LLM_MODEL | 服务基址与模型名 |
| AI_LLM_API_KEY | 由 Python 读取，openai 模式必填 |
| AI_LLM_TIMEOUT_SECONDS | 模型总请求预算，保持低于后端模型等待时间 |
| ESTUDY_AI__INTERNAL_TOKEN | 已有 Rust 与 Python 服务内部凭据 |
| ENGLISH_COMPILER_BATCH | Rust 端每组最多题数，默认 5，范围 1 到 8 |

仅发起新练习、换难度重新出题、提交或主动改写时可能产生模型费用。输入、提醒、播放单词、历史、提示和查看答案都不发起大模型请求。模型可能接收目标词、当前题干、作答和风格，请勿在句子中输入敏感资料。个人改写不传入另一句系统示例。每位学习者最多同时一个推理请求，每分钟最多 12 次，结构不合格时允许一次重新生成。合格题目少于请求量时允许小批量返回。模型不可用时仍能查阅历史、重做已有题目，Compile 还会尝试遮盖真实词典例句，明确标注离线来源。缺乏可信判断时标记待复核，不计首次错误。

## 代码与数据

- `backend/src/compiler/{mod,pool,rules,workspace}.rs` 分别负责鉴权入口与限流、选词与题池、本地判断与定位、答题事务与工作区。新流程使用 `/api/v1/compiler/sessions`，旧版兼容接口为 `POST /api/v1/compiler`，操作由 action 区分，支持 open、start、hint、reveal、submit。请求结构见 `contracts/openapi.json`。
- `ai-service/app/compiler/{prompt,service}.py` 保存专用提示词和 Pydantic 协议。内部接口为 `POST /internal/v1/compiler`，使用原有服务凭据及 OpenAI 兼容客户端。改变判题规则或提示词后更新 Rust 的 VERSION，隔离旧缓存。
- `web/src/pages/compiler/` 中 CompilerPage 管理练习、历史和终端，Editor 与 Diff 按需加载 Monaco，Panels 管理分隔线、逐项检查和知识点分析，types 复用生成的命令类型。Vite 保证拆分的 Monaco 模块按依赖顺序执行。
- `backend/migrations/20261215093000_english_compiler.sql` 新增 biz_compiler_exercise、biz_compiler_session、biz_compiler_task、biz_compiler_attempt、biz_compiler_usage。题目和逐次诊断用 JSON 保存，掌握情况从练习记录计算。公开词库题目按词、版本、等级、模式和难度复用，个人题不进入公开题池。诊断缓存按用户、版本、题目、风格和原始答案隔离，待复核结果不复用。
- `biz_compiler_usage.meta` 记录模型返回的 input_tokens、output_tokens、model、retries。只统计收到了用量元数据的请求，不能替代服务商账单。Workflow Inspector 显示会话级调用次数和输入、输出 Token。
- CET-4 包含 cet4 与 tw_cet4 两套真实四级资料，CET-6 使用 cet6。Personal 取自本人自建词典、薄弱卡片、错词与到期卡。筛选来源时与所选范围取交集。使用已有单词学习事件与到期日，编译结果单独记录，不伪造拼写完成事件，不修改 FSRS 排程。
- 侧栏展示最近 30 组与当前组最近 80 次提交。知识点统计按最近 30 个有确定结论的任务计算。最近 5 题全都无需提示或答案并首次通过时建议提高一档，独立通过不超过 1 题时建议降低一档。建议需要用户主动应用，不改词汇等级。

## 回归

使用 `make lint`、`make test` 和 `make build`。Rust 集成测试使用独立的测试数据库、Redis 与不可用模型场景，避免日常测试产生供应商费用。手工验收时可用两名测试用户验证私有历史隔离和公开题目复用，再用未见过的合理表达检查非标准答案。
