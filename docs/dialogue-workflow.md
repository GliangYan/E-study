# 情景对话如何编排

[返回项目首页](../README.md#情景对话) · [餐厅剧本](../contracts/ai/scripted/01-restaurant.json) · [服务端实现](../backend/src/practice/service.rs)

一局练习围绕一个具体目标展开。以餐厅点餐为例，顾客先请服务员推荐，再确认配料，接着补点饮料，最后询问能否先上面包。每一轮都要听懂上一句、选对语气、把对话向前推进。

系统在开局时准备好完整剧本。选错会改变反馈、尝试次数和得分，后续台词保持一致。这样同一道题可以重试，结束后也能重听当时的原句。

## 从场景到题目

1. 学习者选择难度，输入最多 120 个字符的主题。去掉首尾空白后若为空，后端随机选择分类。
2. [提示词](../ai-service/app/dialogue/prompt.py)先定义地点、人物关系和本局目标，再要求生成连续的 4～8 轮对话。每轮包含对方的英文台词及中文译文、四个回应、各自的中文解析、一条提示和最多两条值得复用的表达。
3. 三个干扰项分别针对答非所问、语气不合适、语法或用词失误。比如 *Give me food now.* 的问题在于它像在发号施令，顾客也没有正面回答服务员是否还需要几分钟。
4. [生成器](../ai-service/app/dialogue/generate.py)清理多余的字段标签，以 [Pydantic 模型](../ai-service/app/dialogue/schema.py)校验结构，再按[内容规则](../ai-service/app/dialogue/rules.py)检查长度、语言、联系方式和链接。比较选项时折叠空白、忽略大小写，拒绝重复选项和正确标记数量异常的题目。
5. 首次输出格式或内容校验失败时，生成器附上具体问题再请求一次。主题被拒绝时直接返回原因。通过后逐轮打乱选项，记录提示词版本、重试次数、耗时与模型用量。Rust 在写库前再次检查轮次、选项数和正确标记。

| 难度 | 编写台词时的要求 | 每句目标上限 |
| --- | --- | ---: |
| A2 | 常用词、现在时、场景固定表达 | 8 词 |
| B1 | 日常短语、现在时与过去时 | 15 词 |
| B2 | 自然口语、短语动词和习语 | 20 词 |
| C1 | 细微的语气差别与地道表达 | 25 词 |

句长是写作指引。程序能检查标记是否唯一，无法保证两个近义选项在真实场景里一定有高下之分。

默认 OpenAI 配置未提供密钥，或显式选用 `scripted` 时，服务读取[内置剧本](../contracts/ai/scripted)。输入完整中英文标题可选中相应剧本，未匹配时使用第一篇，随机模式按分类选取。演示内容带有标记。已配置的模型调用失败时会返回错误。

## 开局与作答时序

```mermaid
sequenceDiagram
    participant UI as React
    participant API as Rust
    participant Q as Redis
    participant AI as Python
    participant DB as MySQL
    UI->>API: 提交主题和难度
    API->>Q: 原子预留今日名额
    API->>AI: 请求完整剧本
    AI-->>API: 返回已校验的场景和各轮题目
    par 准备插画
        API->>AI: 请求场景图与人物图
    and 准备首轮朗读
        API->>AI: 请求尚未缓存的语音
    end
    API->>DB: 在同一事务写入会话与全部轮次
    API-->>UI: 场景与首轮题目
    loop 每次选择
        UI->>API: 会话编号、轮次和选项下标
        API->>DB: 锁定本人会话与当前轮次
        API->>DB: 记录选择，满足结算条件时计分并推进
        API-->>UI: 反馈或本轮解析
    end
    UI->>API: 结束后请求复盘
    API-->>UI: 各轮选择、得分、解析与表达
```

- **防止并发超额。** [配额模块](../backend/src/practice/quota.rs)通过 Redis Lua 脚本为每位学习者预留名额，默认每天 20 局。模型生成并成功保存后保留计数。演示局和开局失败会归还名额。
- **缩短持锁时间。** 剧本和媒体请求在写库事务前完成。没有插图或语音时仍能进行文字练习。[默认配置](../backend/config/default.toml)给开局请求 200 秒，读取当前轮最多等待 10 秒补齐朗读。
- **控制答案可见范围。** [服务端视图](../backend/src/practice/domain.rs)只发送当前待答题目，隐藏正误标记和逐项解析。答错且还可重试时只解释刚选的那一项。本轮结算后才展示完整解析。
- **避免重复计分。** [数据访问层](../backend/src/practice/repository.rs)用 `SELECT ... FOR UPDATE` 锁定会话和轮次。校验归属、状态和轮号后才写入。重复选同一个错误选项或提交过期轮次会收到 HTTP 409，页面重新读取当前状态。

## 为什么一轮需要五段语音

一句对方台词加四个候选回应，都可以单独朗读。页面刷新、鼠标悬停和主动点播可能同时请求同一段音频。

[语音队列](../backend/src/practice/speech.rs)按说话人和文本查询文件缓存，通过 `OnceCell` 合并同一进程里正在进行的合成请求。最多同时执行两项，相邻任务至少间隔 500 毫秒启动，完成后保留 30 秒以减少失败后的重复请求。等待超时后页面先显示文字，后台任务仍可把文件写入缓存。

[播放器](../web/src/pages/practice/useSpeech.ts)优先处理主动点播，快速移过多个选项时只保留最近的悬停请求。缺少录音时可以尝试浏览器语音合成。持有有效媒体路径的人可以读取对应文件，练习场景请使用虚构信息。

## 复现一局 34 分的对话

进入「情景对话」，使用演示模式，输入「餐厅点餐」并选 B1。选项顺序会打乱，请按文本选择。

1. 首轮先选 *Give me food now.* 然后查看提示。再选以 *A few more minutes, please.* 开头的回应。第二次答对得 6 分，提示只扣一次 2 分，本轮得 4 分。
2. 后三轮依次选询问坚果、加点气泡水、等餐时请求面包的回应。若均一次答对，合计 30 分。
3. 完成后打开[复盘页](../web/src/pages/practice/PracticeSummary.tsx)，查看首轮误选原因、正确表达与每轮得分。总分 34/40，得分率 85%，评价为「良好」。

[计分规则](../backend/src/practice/scoring.rs)按首次、第二次、第三次答对分别给 10、6、3 分。查看答案或三次都答错得 0 分。每轮使用提示扣 2 分，最低 0 分。完整对话按 90%、70%、50% 三个分界点评为「出色」「良好」「继续加油」或「再试一次」。中途放弃会保留已得分数，可在历史记录中回看。

## 接口索引

[接口定义](../backend/src/practice/handler.rs)使用统一前缀 `/api/v1/practice`。会话编号和轮次从服务端返回值读取。

| 请求 | 用途 |
| --- | --- |
| `POST /sessions` | 开局，请求体示例为 `{"topic":"餐厅点餐","difficulty":"B1"}` |
| `GET /sessions/{id}` | 恢复当前进度，或在本轮结算后取下一轮 |
| `POST /sessions/{id}/turns/{n}/attempts` | 提交选择，如 `{"choice":0}`。下标为当前显示顺序的 0～3 |
| `POST /sessions/{id}/turns/{n}/hint` | 读取本轮提示 |
| `POST /sessions/{id}/turns/{n}/reveal` | 查看答案并结算本轮 |
| `POST /sessions/{id}/abandon` | 提前结束 |
| `GET /sessions/{id}/review` | 已结束会话的逐轮复盘 |
| `GET /history/{page}` | 分页查询本人的历史记录 |

[生成契约测试](../ai-service/tests/test_dialogue_contract.py) · [生成失败与重试](../ai-service/tests/test_dialogue_generate.py) · [并发与计分](../backend/tests/practice.rs) · [交互反馈](../web/src/pages/practice/PracticeRound.test.tsx) · [语音播放](../web/src/pages/practice/useSpeech.test.tsx)
