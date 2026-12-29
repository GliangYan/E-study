<div align="center">

# E-study

**把今天背过的词写进句子，在真实场景里练习听懂和回应。**

### [▶ 免登录在线体验](https://gliangyan.github.io/E-study/)　·　[直接练听力](https://gliangyan.github.io/E-study/#/listening)　·　[Vercel 备用入口](https://e-study-demo.vercel.app/)

[语法训练](#语法训练) · [情景对话](#情景对话) · [情景听力](#情景听力) · [词汇与复习](#词汇与复习) · [工程难点](#工程难点) · [快速开始](#快速开始)

</div>

![E-study 首页，环绕地球的学习入口与学习日历](docs/images/home.jpg)

**“取消预订”怎么说？** 你可能知道 `cancel`，写句子时却用了 `decided to cancelled`。改对词形之后，给餐厅打电话又得考虑语气。说 *Cancel my booking.* 还是 *Could I cancel my reservation for two tonight?*

E-study 是一款可自托管的开源英语学习应用。你可以用**英语编译器**诊断语法错误，在**情景对话**中选择合适的回应，或在**情景听力**中扮演服务员、酒店前台等角色，听懂对方的要求并用中文记录。词典、错词本和 FSRS 间隔复习帮你巩固练过的词。

**免登录，打开就能练。** 在[英语编译器](https://e-study-demo.vercel.app/#/compiler)里直接提交第一句，试试定位错误，再把 `cancelled` 改成 `cancel`。也可以从[听顾客点单](https://gliangyan.github.io/E-study/#/listening)、[练习餐厅对话](https://gliangyan.github.io/E-study/#/practice)、[单词拼写](https://e-study-demo.vercel.app/#/vocab/study)或[猫咪复习](https://e-study-demo.vercel.app/#/vocab/review)开始。

> GitHub Pages 体验版提供 11 道语法练习、4 套对话、随机组合的餐厅听力和 14 个场景词。浏览器在本机判题和保存记录。想指定角色生成全新听力，或使用模型判题，请按[快速开始](#快速开始)部署完整版并配置模型。

## 语法训练

### 一句病句如何变成一次练习

在「英语编译器」选择 **CET-4 → 今日已学 → Debug**。假设今天学过 `cancel`，编辑器给出下面这句话。

> She decided to **cancelled** the reservation.

先独立修改，按 `⌘ / Ctrl + Enter` 提交。点开 **Problems** 可以跳到问题片段。卡住时再逐级查看提示，或者用 **Quick Fix** 对照参考修复。应用参考答案会记为查看答案。

![英语编译器用下划线标出 cancelled，右侧提供分级提示，下方显示诊断](docs/images/compiler.jpg)

<details>
<summary><strong>展开看这道题怎样出题、诊断和复练</strong></summary>

1. **确定考点。** 参考句是 *She decided to cancel the reservation.* 过去时由 `decided` 表达，`decide to` 后接动词原形。出题时把 `cancel` 换成 `cancelled`，保留主语和原意。
2. **验证题目。** 服务端检查错误片段能否唯一定位，按修复表逐项替换后必须还原参考句。若一道主谓一致题靠改主语才能成立，校验会拒绝它。
3. **判断作答。** 原样提交病句会得到已知诊断。改成参考句可在本地通过。写成 *She made up her mind to cancel the reservation.* 时，系统会在本地规则和个人缓存都未命中后，请模型判断改写是否保留了原意。
4. **保留学习过程。** 独立通过、修改后通过、提示后通过和查看答案分别记录。点「从错题新建分支」只重做这一题，原记录和单词复习日程都会保留。

</details>

### 四种练法，各自检查什么

| 练习模式 | 同一个词的不同任务 | 判定依据 |
| --- | --- | --- |
| **Compile · 语境填空** | Could I `___` my reservation? | 校验题干、多空答案组合和已知误填。保留大小写与标点差异。 |
| **Debug · 语法改错** | She decided to cancelled the reservation. | 核对原始错误和参考修复。其他写法按语法与原意判断。 |
| **Refactor · 表达改写** | 把 *Cancel my booking.* 改成礼貌的请求。 | 对照修改前后的文本，分别说明语法修正、风格变化、含义和适用场合。 |
| **Unit Test · 自由造句** | 用 `cancel` 描述昨天的决定，并用 `because` 说明原因。 | 先检查目标词及词典收录的词形，再按题目列出的时态、从句和语义要求逐项反馈。 |

### 从选词到下一题

词汇范围和语法难度可以分开选。例如，在四级词库中取「历史错词」，用简单句练单一考点，换到更高难度再练复句、搭配和多处修正。**难度调整需要学习者确认。**

```mermaid
flowchart TD
    A["词库与学习记录"] --> B["选词并查找未做过的题"]
    B -->|找到题目| C["校验题目，等待作答"]
    B -->|缺题| P["模型批量出题或使用词典例句生成填空题"]
    P --> C
    C --> D{"本地规则能判断吗？"}
    D -->|能| G["汇总诊断"]
    D -->|不能| E{"本人有相同作答记录吗？"}
    E -->|可复用| G
    E -->|没有| F["模型按任务清单检查"]
    F --> G
    G --> H{"保存本次结果"}
    H -->|通过| I["下一题、调整难度或结束"]
    H -->|需修改| J["定位错误，给出提示"]
    H -->|待复核| K["不记首次错误，可重新提交"]
    J --> C
    K --> C
```

**一次提交不一定需要一次模型调用。** 参考答案和已知误填可以本地判断。个人诊断缓存按用户、题目、版本、作答原文和风格隔离。无法可靠判断时显示「待复核」，不把这次结果当作确定的错误，也不复用它。

[编译器操作指南](docs/english-compiler.md) · [LangGraph 节点、检查点与错题分支](docs/compiler-workflow.md) · [出题校验](ai-service/app/compiler/service.py) · [判题规则](backend/src/compiler/rules.rs)

## 情景对话

### 从一句场景描述到一整局

可以输入“打电话给餐厅，取消今晚的双人订位”，也可以留空随机练习。生成模式按 A2、B1、B2、C1 设置词汇、句长和语气要求。每局先编排好 **4～8 轮**，每轮都有对方的台词、中文译文、四个回应、提示和逐项解释。选错可以重试，后续剧情沿预设的场景推进。

![情景对话的场景输入、餐厅示例和四档难度选择](docs/images/practice.jpg)

### 一局实测，为什么得到 34 分

下面是随仓库提供的[餐厅点餐剧本](contracts/ai/scripted/01-restaurant.json)。服务员问 *Are you ready to order, or would you like a few more minutes?* 同样是英文句子，选哪一句取决于对方正在问什么，以及你想怎样把话题接下去。

| 轮次 | 对话任务 | 可以带走的表达 | 本次得分 |
| --- | --- | --- | ---: |
| 1 | 还没选好菜，请服务员推荐 | *A few more minutes, please. It's my first time here — what would you recommend?* | 4 |
| 2 | 听完推荐，确认菜品是否含坚果 | *Could you tell me if it contains any nuts?* | 10 |
| 3 | 明确答复，再加点一杯气泡水 | *Could I get a glass of sparkling water as well?* | 10 |
| 4 | 等餐时询问能否先上面包 | *Could I have some bread while I wait?* | 10 |

第一轮先选了 *Give me food now.* 这句话像在下命令，也没有回答是否准备好点餐。查看提示后，第二次选对得 6 分，提示扣 2 分。即使重复请求同一条提示，也只扣一次。后三轮都一次选对，总分为 **4 + 10 + 10 + 10 = 34 / 40**。

![餐厅点餐实测复盘，首轮先误选再答对，最终得分 34 分，并汇总可重听的表达](docs/images/recap.jpg)

### 对话如何编排

```mermaid
flowchart TD
    A["场景、角色与难度"] --> B["预留名额，准备完整剧本"]
    B --> C{"结构、语言和选项校验"}
    C -->|首次格式不合格| D["带具体问题重试一次"]
    D --> C
    C -->|最终失败| E["归还名额，返回原因"]
    C -->|通过| F["并行准备插画与首轮语音"]
    F --> G["整局入库，只发当前轮"]
    G --> H{"选择回应"}
    H -->|选错且还有机会| I["解释所选项，允许提示"]
    I --> H
    H -->|答对、三次错误或查看答案| J["结算本轮"]
    J -->|还有下一轮| G2["取下一轮，补齐缺失语音"]
    G2 --> H
    J -->|最后一轮| K["逐轮回顾、重听、整理表达"]
```

出题时要求三个干扰项分别体现**答非所问、语气不当、语法或用词失误**。程序会检查选项去重、唯一正确标记和字段格式。语境是否自然、两个近义回答是否都说得通，仍需要结合具体题目判断。

[对话编排详解与接口时序](docs/dialogue-workflow.md) · [出题提示词](ai-service/app/dialogue/prompt.py) · [服务端计分](backend/src/practice/scoring.rs) · [回放界面](web/src/pages/practice/PracticeSummary.tsx)

## 情景听力

[试一局餐厅听力](https://gliangyan.github.io/E-study/#/listening)。听到 *Could I get a side salad instead of fries?* 时，试着在小票上选出顾客真正想要的配菜。选错了也会保留你的记录，结算时可以对照要求重听原音。

![情景听力体验版，听顾客用英语点单，在中文面板选择并核对订单](docs/images/listening.jpg)

在「情景听力」中选择服务员、酒店前台、出租车司机，或输入自己想扮演的角色。留空也能直接开始。系统自动安排场景和发声者，每局生成六段英文语音和中文选项。空格播放或暂停，数字键 1～3 选择。可以重听或切到 0.8 倍速，答后查看原文和关键词。

每局单独计分，每项 10 分，满分 60 分。续练沿用原题。错项复习按实际题数单独计分，原成绩保留。免登录静态版从已有录音随机组合餐厅订单。

[角色设置、录音准备与计分说明](docs/listening.md)

## 词汇与复习

**分组记词。** 新词每 7 个一组，先跟写、再拼写，之后打乱顺序做整组听写和默写。敲错的词会在本轮结束后单独出现。你可以自建词典、设定每日目标，或从「今日已学」取词继续造句。

![学习 cancel 的拼写、词形与例句](docs/images/study.jpg)

**猫咪陪练。** 根据释义或发音拼写到期词，小猫会跟着你敲键盘。正式复习使用 FSRS，根据学习历史和本次错误次数计算下次复习时间。结束后可以只重练错词。没有到期词时可试用 10 个示例词，自由练习不会改变排程。

![复习时，猫咪的电脑同步显示刚敲下的字母](docs/images/review.jpg)

## 工程难点

| 要解决的问题 | 实现与取舍 | 验证入口 |
| --- | --- | --- |
| 模型生成的一组题里混入坏题 | [逐题校验](ai-service/app/compiler/service.py)目标词、空格与修复表。批次结构正确时保留合格题，允许小批量返回。 | [不一致判分与部分合格题](ai-service/tests/test_compiler.py) |
| 同一个词出现两次，编辑器标错位置 | [Rust](backend/src/compiler/rules.rs) 在原文中只定位唯一匹配，按 UTF-16 计算偏移。[前端](web/src/pages/compiler/types.ts) 再核对文本，定位不可靠时仅显示解释。 | [重复片段和表情符号](backend/src/compiler/rules.rs#L238) |
| 刷新、断线或从历史错题重新开始 | [LangGraph](ai-service/app/compiler/workflow.py) 在等待动作时保存 MySQL 检查点。重做从错误提交前分出独立线程，原记录保持不变。 | [跨连接恢复和分支测试](ai-service/tests/test_workflow.py) |
| 双击提交、两个页面同时作答 | [编译器](backend/src/compiler/flow.rs) 校验请求编号与中断编号。[情景对话](backend/src/practice/service.rs) 在事务中锁定会话与当前轮，计分和推进一起提交。 | [并发回归脚本](scripts/test-compiler-workflow.mjs) · [并发计分测试](backend/tests/practice.rs) |
| 网络响应提前暴露正确选项 | [后端视图](backend/src/practice/domain.rs) 在本轮结束前隐藏各选项的正误和解析。答错时只返回已选项的原因。 | [会话与权限测试](backend/tests/practice.rs) |
| 一轮有五段语音，刷新会触发重复合成 | [语音队列](backend/src/practice/speech.rs) 按角色和文本合并请求，限制并发。超时先显示文字，后台继续生成，后续读取复用文件。 | [播放器抢占和回退测试](web/src/pages/practice/useSpeech.test.tsx) |

**本次开源版本验证**　Rust 559 项通过，Python 281 项通过，Web 630 项通过，共 **1,470 项**。另有 3 个 Rust 文档示例标记为忽略。使用独立 MySQL 和 Redis 验证了空库迁移、重复迁移、错题分支和四轮演示对话。模型测试采用模拟响应，未评测在线模型的教学准确率。

## 快速开始

当前一键启动脚本面向 **macOS**。先准备 Xcode 命令行工具、Rust 1.100+、Node.js 24+、uv 和 MySQL 8.0 程序文件。详见[安装指南](docs/dev/setup.md)。

```bash
git clone https://github.com/GliangYan/E-study.git
cd E-study
make setup
make dev
```

打开 [本地应用](http://127.0.0.1:5173)，注册学习账号并登录。首次启动会安装 **CET-4 · Type Words** 的 2,607 个词。进入「单词学习 → 词典库」，选中这本词典，回到「今日任务」即可开始。

需要六级、考研、雅思等扩展词典时，在项目根目录另开终端运行以下命令。

```bash
make fetch-ecdict
make import-ecdict
```

### 本地预览在线体验版

使用 Node.js 24 或更高版本。在仓库根目录运行以下命令，无需启动后端和数据库。

```bash
cd web
npm ci
npm run build:pages
npm exec -- vite preview --mode pages --outDir dist-pages
```

访问终端显示的地址下的 `/E-study/`。体验版使用[独立前端入口](web/src/demo/main.tsx)和哈希路由，直接打开练习链接或刷新都能回到应用。GitHub Pages 从 `gh-pages` 分支根目录发布，更新源码后需要重新构建并发布 `web/dist-pages/` 里的文件。发布分支同时保留 `.nojekyll`、`LICENSE` 和对应的源码链接。

### 部署到 Vercel

在 Vercel 导入此仓库，项目根目录保留为仓库根目录，选择 Node.js 24。保留 [vercel.json](vercel.json) 中的构建设置。构建时需要同时读取 `web/`、对话剧本 `contracts/ai/scripted/` 和听力配置 `contracts/listening.json`。体验版无需填写数据库地址、登录密钥或模型凭据。

| 托管方式 | 从仓库根目录构建 | 发布目录 | 网站路径 |
| --- | --- | --- | --- |
| Vercel | `npm --prefix web run build:vercel` | `web/dist-vercel/` | `/` |
| GitHub Pages | `npm --prefix web run build:pages` | `web/dist-pages/` | `/E-study/` |

两个站点使用同一个体验版入口。浏览器按站点分别保存进度，换网址后不会自动同步学习记录。

当前 [Vercel 站点](https://e-study-demo.vercel.app/) 采用静态文件部署。推送代码到 GitHub 后，需要重新发布才能更新该站点。维护者可在项目根目录使用以下命令，在已授权的 Vercel 账号下更新已有项目。

```bash
npm --prefix web ci
npm --prefix web run build:vercel
cp LICENSE web/dist-vercel/LICENSE.txt
printf 'E-study · GPL-3.0-only\nhttps://github.com/GliangYan/E-study/tree/%s\n' "$(git rev-parse HEAD)" > web/dist-vercel/SOURCE.txt
npx vercel deploy web/dist-vercel --project e-study-demo --prod
```

## 模型与隐私

| 配置 | 可以体验什么 |
| --- | --- |
| 默认配置，无需模型密钥 | 词汇学习、猫咪复习、学习统计和内置演示对话。英语编译器在有合适词典例句时可尝试生成离线填空题。 |
| 配置语言模型 | 生成自定义情景对话，扩展编译器出题、改写和判题。支持 OpenAI 兼容接口和本地 Ollama。 |
| 配置语言模型和百炼语音服务 | 按角色随机生成情景听力，每局使用同一位发声者。第三方服务可能收费。 |
| 配置百炼图片与语音服务 | 为情景对话生成场景插画和语音。 |

- 将本地配置保存在 `.env`，参考[环境变量模板](.env.example)。使用百炼时可运行 `make ai-key`，配置后重启服务。
- 使用外部模型时，场景描述、目标词、题目、作答或朗读文本可能发送给所选服务商。练习时请用虚构的姓名、订单号和联系方式。
- 提交问题时请删去日志中的个人信息、密钥、令牌和 Cookie。开发环境默认面向本机，请勿直接暴露到公网。

## 开发指南

| 模块 | 主要技术 | 职责 |
| --- | --- | --- |
| [web](web) | React、TypeScript、Three.js、Monaco | 交互界面、拼写练习、3D 场景和句子编辑器 |
| [backend](backend) | Rust、Axum、SQLx | 登录与权限、选词、学习记录、判题和 API |
| [ai-service](ai-service) | Python 3.12、FastAPI、LangGraph | 对话和题目生成、语义反馈、练习状态恢复 |
| [infra](infra/local) | MySQL、Redis | 业务数据、工作流检查点、缓存与限流 |

`make check` 检查本机环境，`make test` 运行测试，`make lint` 检查代码，`make build` 构建前端。后端集成测试需要本地 MySQL 和 Redis。

[英语编译器用法](docs/english-compiler.md) · [工作流与错题分支](docs/compiler-workflow.md) · [本地接口文档](http://127.0.0.1:8000/api/docs/) · [3D 场景与素材制作](tools/world/README.md)

## 许可与致谢

E-study 原创代码以 [GNU GPL v3.0](LICENSE)（`GPL-3.0-only`）发布。第三方词库、素材和组件保留各自的许可与署名。

- [Type Words 四级词库](backend/data/typewords/README.md)提供词序、例句和词汇资料。扩展词典来自 [ECDICT](https://github.com/skywind3000/ECDICT)，按需下载。
- 地球贴图来自 Solar System Scope，银河全景来自 ESO / S. Brunier，岩石模型来自 Poly Haven 的 Rico Cilliers。详见[素材来源、改动与许可](web/public/world/credits.txt)。
