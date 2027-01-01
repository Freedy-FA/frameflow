# 开发交接

[开发入口](../../AGENTS.md) · [任务索引](MAP.md) · [架构](ARCHITECTURE.md) · [时间线](EDITOR.md)

这里留给下一次接手的人。先读当前用户目标，再用 `git status --short --branch`、`git diff --stat`、`git diff --cached --stat` 和 `git log -3 --oneline` 核实现场。此页只记录上次核对时的状态。

## 2026-12-31　建立开发上下文

**基线**　核对时位于 `main`，HEAD 为 `76ba1b0`，本机工作树另有多项进行中的代码、测试和文档。下表描述工作树里能看到的功能，单独检出该提交可能缺少其中的文件。先核对目标分支和未跟踪文件，再判断是否需要实现。不能据此推断已合并、已发布或已在真实平台验收。

**本次范围**　补充开发入口、任务到测试的索引、架构、时间线示例、交接页和离线文档检查。产品功能由现有工作树提供。操作 Skill 仍只指导剪片，开发说明独立放在源码里，避免混入交给剪片用户的提示词。

| 如果续做这部分 | 先核对的边界 | 复现入口 |
| --- | --- | --- |
| CLI、MCP、等待与试剪 | 服务端、两个客户端和编译进程序的 Skill 应来自同一工作树。会话建议在重启后失效 | [服务与客户端](MAP.md#服务与客户端) |
| 热点和视频模板 | 用本机快照区分发布时间、入榜时间与归档，保持离线用例可复现 | [选题与创作](MAP.md#选题和素材) |
| 画面批注、运镜、历史剪法 | 先核对工程和批注两层版本。命名版本、已保存试剪和当前时间线有不同用途 | [时间线开发指南](EDITOR.md) |
| 交接与重连 | 区分从成片任务拿交接文件和从工程直接打包源素材，核对授权、失败回滚和新工程 ID | [工程包测试](../../tests/editor_package.py) 与[浏览器用例](../../tests/editor_package_ui.py) |

**排查示例**　若新测试报 `unexpected argument`，先看同一路径下程序的 `--help`。本次 `timeline relink --dry-run` 及操作 Skill 在构建之后更新，导致工程包、MCP SDK 和会话测试失败。固定同一份源码与测试，执行 `cargo build --locked --bins` 并重跑，三项均通过。Windows 上若正在运行的程序占用文件，可另设 `CARGO_TARGET_DIR`，避免结束别人的进程。

**验证范围**　Windows 本机隔离副本，使用临时资料库、合成媒体和模拟服务。`python tests/agent_context.py` 通过。按[验证指南](../DEVELOPMENT.md#验证)跑了格式、构建、Clippy、19 个 JS 语法检查、`cargo test --locked` 及两项额外集成测试，95 个 Rust 测试通过。40 个只需程序路径的 Python 业务脚本和续作演练通过，语音用例结果按输入分列如下。未使用真实平台账号、计费模型或对外发布。跨平台结果要另查 [CI](../../.github/workflows/ci.yml)。

产品背景可查[创作者调研与试用假设](../research/2026-12-30/README.md)。其中的建议和实验计划需要结合当前需求重新判断。

### 2027-01-01　离线转写中的双引号已修复

Windows 上 FFmpeg 9.0.2 的 `whisper` 滤镜处理[试用包](../EPISODES.md)中的 `参考/上期参考.mp4`（35 秒）时，曾输出包含未转义双引号的 JSON，导致转写返回 HTTP 400。[speech.rs](../../src/studio/editor/speech.rs) 的 `subtitles` 先解析标准 JSON，仅在失败后尝试恢复滤镜固定三字段格式的引号。[语音识别用例](../../tests/editor_speech.py)已在两段普通话样片上通过，核对了 MCP 摘要、试剪前工程不变、剪句预览与临时文件清理。

复现时沿用[开发入口](../../AGENTS.md)的 `$server`，把 `$model` 设为本机 `ggml-small-q5_1.bin` 的路径，`$kit` 设为已解压的合成试用包目录。模型和样片均为可选输入。识别文本可能随环境改变。

```powershell
python -X utf8 tests/editor_speech.py $server $model (Join-Path $kit "参考/上期参考.mp4")
```

以下最小复现已纳入 Rust 回归测试。`recognition_preserves_quotes_and_timing_from_whisper` 核对台词、引号和起止时间，`recognition_rejects_damaged_rows_even_after_valid_speech` 核对损坏的时间字段、重复键和拼接对象。

```text
{"start":15000,"end":19000,"text":"点一下"待处理",看数字怎么变。"}
```

## 2026-12-31　接续画面批注

在同一 `main` 工作树（基线 `76ba1b0`）补上[固定编号和重叠选择](EDITOR.md#批注编号和时间线分组)。按 `#03` 查找不受时间排序、解决状态和删除其他批注的影响。旧数据只在正常保存时写回。保留 UUID 与双版本检查，短编号不能单独授权修改。

Windows 本机的 `cargo test --locked`、两项另跑的集成测试、Clippy 严格检查、[批注接口测试](../../tests/editor_review_flow.py)与[浏览器测试](../../tests/editor_reviews_ui.py)已通过。额外用旧示例副本复核读取不改文件、并发冲突、98 条同帧批注与窄屏选择。后续若调整编号规则，优先复查删除所有批注再重启的场景。未在真实平台发布。

## 2026-12-31　把一版剪辑移到空资料库

在 `main` 工作树（基线 `76ba1b0`）补上[可编辑工程包](../EPISODES.md#换机继续剪)。从当前剪辑或命名版本直接选择所需原件，避免为了换机先导出 MP4。普通 `save_handoff` 仍不附源文件。新包校验快照和原件，旧附源素材交接包继续走原来的画幅目录。批注和撤销历史均留在源工程。

Windows 上的[工程包回归](../../tests/editor_package.py)、[浏览器操作](../../tests/editor_package_ui.py)和 Python MCP SDK 已通过。WSL Ubuntu 也通过了工程包、旧交接包和 MCP 会话测试。内置海岸素材与合成旁白的 360 帧示例，在 Windows 上迁移前后的解码画面及音频相同。另经 WSL Ubuntu 重连再打包，返回 Windows 后保留 30 个运镜关键帧。若改变存储格式，先核对离线检查、下载时的工程和版本匹配，以及损坏文件的导入回滚。未向外发布。

此前 [editor_groups.py](../../tests/editor_groups.py) 中无授权重连偶发 Windows 10053。2027-01-01 用 4 MiB 请求复现后，[portable.rs](../../src/studio/editor/portable.rs) 对已经在发送的请求限时、限量分块丢弃正文，不创建暂存目录。带 `Expect: 100-continue` 的请求直接返回 HTTP 400。[工程包回归](../../tests/editor_package.py) 覆盖两种拒绝路径并核对资料库保持为空。

## 2026-12-31　Agent 导入旁白和配乐

`main` 工作树（基线 `76ba1b0`）新增 [CLI 和 MCP 音频导入](../TIMELINE.md#导入旁白和配乐)。共用 [audio.rs](../../src/client/audio.rs) 的上传和查询逻辑。保留原有上传端点的首字段 `file` 和编号回包。`timeline-source` 额外返回探测秒数，旧服务可按帧数换算。声音图层通过 `ops` 交给现有预检和写入流程，导入不需要工程编号。若查询失败，先核对错误中的 `audio_id`，避免重复导入。

Windows 本机构建和 WSL Ubuntu 的 [入口](../../tests/entrypoint.py)、[会话](../../tests/mcp_session.py) 和[真实试剪](../../tests/agent_timeline.py)均通过。另在 Windows 用临时资料库核对旧服务、真实 MCP SDK、预览混音、超长旁白和撤销。已有服务未重启，未发布。使用新工具需切换到新构建的客户端并重新启动 MCP 会话。

## 2026-12-31　续修未提交改动的五项审查问题

基线 `main` 的 `76ba1b0`。带请求编号的时间线任务按[原导出与最新转码](../DEVELOPMENT.md#agent-查询和等待任务)分别取文件、画幅和预览，后续转码后重提原请求仍返回 409。CLI 和 MCP 会拒绝旧服务把完整工程当成小范围查询结果的回包。热点按每条作品的核验时间到期，关闭自动更新也会移除过期条目，保留收藏。批注界面测试等待过期提示出现。[调研检查](../research/2026-12-30/evidence.md#5-复现命令)在没有本地附件时可直接运行，另用 `--kit` 核对指定 ZIP。已忽略根目录的 `target-agent/`，保留原有构建文件。

Windows 本机 97 项常规 Rust 测试及 2 项额外集成测试、Clippy 严格检查、[任务](../../tests/agent_tasks.py)、[模拟旧服务](../../tests/mcp_session.py)、[热点](../../tests/trends_ui.py)与[批注](../../tests/editor_reviews_ui.py)等回归通过。另加 220 毫秒响应延迟复核批注，重做 X、Y 两组共四份预览并比对记录。WSL Ubuntu 在不含 `output/` 的副本中通过 96 项常规 Rust 测试、入口、会话、任务、时间线、批注接口、热点和调研检查。原有服务未重启，使用新行为需切换到同一版服务、CLI 和 MCP。未向真实平台上传或发布。

## 2027-01-01　工程包预检与版本核对

基线 `main` 的 `76ba1b0`。新回归模拟请求当前 v4 却收到命名版本 v1 的素材清单，以及从已勾选的版本切换时预检失败。CLI 和 MCP 只返回与请求匹配的 [PackInventory](../../src/studio/editor/portable/package.rs) 字段，核对素材数和字节合计，拒绝错误清单。网页发起预检时立即清掉上次授权，下载前核对 ZIP 类型、工程编号与剪辑版本。流式响应头供网页核对，离线验包仍用 `timeline relink --dry-run` 读取快照和原件。

上轮的 [MCP 旧服务测试](../../tests/mcp_session.py) 覆盖重连、另存、预检和提交时误回完整工程的情形。写入可能已完成时按 `project_id` 查找，避免重复操作。[热点浏览器回归](../../tests/trends_ui.py) 覆盖刷新晚于作品查询返回时按链接合并并保留较新的核验时间。

## 2027-01-01　交接 ZIP 完整性和热点到期

基线 `main` 的 `76ba1b0`。此前空视频和 CRC 错误的普通交接 ZIP 都能保存成功，重名的 `project.json` 也能通过离线验包。[交接下载](../../src/client/download.rs) 现按目录核对每份快照的工程、版本和画幅，逐项读取并核对 CRC。[重连](../../src/studio/editor/portable.rs) 与下载均先检查 ZIP 目录一致性。网页、CLI 和 MCP 核对交接响应的任务编号和原件范围。兼容旧服务的限制见[交接说明](../EPISODES.md#用-agent-保存交接文件)。

[热点页](../../web/trends.js) 关闭自动请求后仍按本机时间更新旧缓存标记，移除超过时限的普通榜单和归档，重新应用发布或入榜时间筛选。用[浏览器时钟](../../tests/trends_ui.py)复核请求次数、收藏和正在编辑的选题。

Windows 与 WSL Ubuntu 使用同一份隔离源码。Windows 通过 99 项常规 Rust 测试、2 项额外集成、42 个常规 Python 脚本、两段离线语音、续作演练的 4 份成片完整解码、严格 Clippy、格式、19 项 JS 语法和开发文档检查。Ubuntu 通过 98 项常规 Rust 测试、21 个 CI 业务脚本和离线文档检查。测试期间另有导演模块并行写入，以上结果仅对应写入前的快照。未重启原服务，未对外发布。

## 2027-01-01　转码预览和并发试剪

基线 `main` 的 `76ba1b0`。先补完上次的兼容性复查。用原服务程序的副本和临时空库生成两种画幅，新 CLI 和 MCP 都能从没有选择响应头的旧服务下载 ZIP 和 SRT，两个画幅各解码 120 帧。旧式附源素材 ZIP 的离线检查和跨库重连也通过了。

[任务摘要](../DEVELOPMENT.md#agent-查询和等待任务)现在按同一组字段返回，客户端检查筛选、分页与忙闲状态。任务仅导入或分析过时，显式等待转码会报 `output_unavailable`。同一任务再次转码成功后，带旧 `render_id` 的预览链接返回 409，修改标题不影响链接。旧服务没有此编号，核对某次转码请用 `output_path`。合成期间工程发生变化时，当前剪辑、试剪和混音会像抽帧和命名版本一样返回冲突。

Windows 首轮通过 43 个常规 Python 脚本、两段离线转写和四份 35 秒成片的完整解码，Ubuntu 通过 21 个 CI 脚本。首轮格式检查在并行开发的导演模块中发现差异。同步该模块的更新并补测标题修改后，第二份隔离副本在 Windows 通过格式、严格 Clippy、21 项 JS 语法、99 项常规 Rust 测试、2 项额外集成及 9 个重点脚本，Ubuntu 通过 98 项常规 Rust 测试和 7 个重点脚本。两端均复跑了[任务回归](../../tests/agent_tasks.py)、[双客户端试剪](../../tests/agent_timeline.py)和[模拟服务](../../tests/mcp_session.py)。

改动转码命名时留意[转码编号的来源](ARCHITECTURE.md#常见改动怎样做到各端一致)。测试均使用独立资料库，未重启原服务或对外发布。

## 下一次怎样交接

有跨会话事项时更新同主题的记录。多人并行时先重读，只改自己负责的段落，保留其他未决项。把长期有效的设计理由移入架构或专题页，让 Git 保留已结束的历史。可以直接按以下四项填写。

- **日期、基线和目标**　当前分支、短提交号、相关未提交变更，用户想完成什么。
- **完成与取舍**　已改入口、保持了哪些兼容行为、为什么。区分本次改动与原有工作。
- **验证证据**　平台、实际命令、结果、失败或跳过原因。区分本地模拟、真实环境与发布状态。
- **待续事项**　剩余问题、最小复现、第一处要看的函数或测试、完成条件。没有待续项就直接注明。

只写可复现的相对路径、合成数据和脱敏结果。私有配置、账号、原片、用户批注和长日志留在本机。

## 2026-12-31　VibeMotion 风格复刻样片

在独立资料库 `tmp/vibemotion-run` 中完成一条本地原创风格化复刻样片，未导入或复制抖音原片。公开样本的本地核验快照位于 `output/VibeMotion-20261231/lookup-test/trends/douyin_video.json`，最新样本为 2026-12-29 的 VibeMotion 作品，快照内点赞最高样本为 2026-12-22 的年度总结作品。使用内置「节拍快剪」Skill，七镜头时长为 1/1/0.5/0.5/1/2/3 秒，素材为 Frameflow 内置海岬插画的本地运动合成片段，并加入本地合成节拍音轨。

成片为 `output/VibeMotion-20261231/episode/episode-vibemotion-20261231.mp4`，清单为同目录 `episode-manifest.json`。FFprobe 核对 1080×1920、9 秒、H.264/AAC、48 kHz，完整解码通过。`python tests/entrypoint.py target-agent/debug/frameflow.exe` 与 `python tests/mcp_session.py target-agent/debug/frameflow.exe` 均通过。未发布、未上传，热点抖音分享页在本机实时核验曾因访问限制返回 400，因此以已有核验快照和公开页元数据为依据。

## 2026-12-31　AI 抖音样片续作复核

沿用 `output/AI-20261231` 的原创硬币实验成片，补做了一次独立 Frameflow 启动、健康检查、抖音分享页链接核验和完整解码。正片 `deliver/AI剪辑看懂硬币了吗.mp4` 为 1080×1920、30 fps、51.033 秒、H.264/AAC，SHA-256 与 `deliver/SHA256.txt` 一致，FFmpeg 完整解码通过。`python tests/agent_context.py`、`python tests/entrypoint.py target-agent/debug/frameflow.exe` 和 `python tests/mcp_session.py target-agent/debug/frameflow.exe` 均通过。

抖音分享页核验受限流影响，同一批链接的两次调用分别返回 4/6 和 1/6 成功。结果摘要写入 `output/AI-20261231/research/link-check-followup.json`，不能把失败链接当作作品不存在。原选题依据仍以 `deliver/抖音AI博主与选题依据.md` 和 `research/` 内的核验快照为准。未下载或复制抖音原片，未上传、发布或调用真实平台账号。

## 2027-01-01　火柴人白板讲解入库

在 `main` 工作树（基线 `76ba1b0`）续完[火柴人白板讲解](../CREATION.md#火柴人白板讲解)。实现为本机视频模板和六段原创无声动画，提供可编辑台词和动作标记。网页、CLI 和 MCP 共用[入库逻辑](../../src/studio/skills/packs.rs)。不执行第三方 Skill 脚本，不按新台词生成新动作。海岸示例保留原接口和素材编号。动画成品、绘制源文件及测试都是新增文件，打包源码时留意未跟踪项，见[重绘说明](ARCHITECTURE.md#内置动画和插画)。

Windows 上通过格式、Clippy、JS 语法、常规 Rust 测试及两项额外集成测试。Windows 和 WSL Ubuntu 均通过入口、MCP 会话及[素材包回归](../../tests/skill_materials.py)。Edge [浏览器测试](../../tests/skill_materials_ui.py)覆盖 390 和 1440 像素宽度、刷新、保留选材、镜内标记与字幕。六段动画与封面在本机重绘后字节一致。将可编辑工程包重连到空库，迁移前后两次时间线导出解码的 480 帧逐帧一致。

本机样片和独立试用构建位于 `output/Stickman-20270101/`。Windows 试用 ZIP 内附成片、工程包和单独命名的六段动画素材包。试用脚本使用端口 18796 和随附的 `Windows/data`。启动检查按 UTF-8 读取健康状态，避免中文路径被误判为其他资料库。已在含中文和空格的临时目录解压复测，核对工程直达、六个原件和 H.264 播放。模拟同端口指向其他资料库时，脚本未打开工程，试用资料库文件不变。

原有的三模板构建也在临时库中通过了两种导入测试。用 Edge 重连工程 ZIP 可一次取回六段动画、台词和标记。另一种方式是单独导入 `SKILL.md`，批量选择六段 MP4 按镜号加入主轨，再导入 SRT，核对 480 帧和六行字幕。未重启原服务，未修改原资料库，未对外发布。原服务要使用内置按钮需切换到包含本次改动的构建。

## 2027-01-01　补齐火柴人导演 Skill 交付层

在同一工作树上新增 [directing-stickman-videos Skill](../../.agents/skills/directing-stickman-videos/SKILL.md)，把网页、CLI 和 MCP 的导演流程写成可发现的 Agent 指令。它说明 A1–A10 模型分镜与 B1–B15 本机代码动画的边界、`catalog → plan → prompts → preview/sample → take → render` 顺序、模型同意、素材使用权和本机交付检查。原有 Frameflow 操作 Skill 只增加了指向，不改变普通时间线流程。

新增 [director_cli.py](../../tests/director_cli.py) 覆盖 25 个画风、CLI 计划、提示词返回和模型同意拒绝，[mcp_sdk.py](../../tests/mcp_sdk.py) 也核对了离线 `get_stickman_skill`。此前打包只带主操作指南，导演指南中的两处链接又少退一级目录。[打包流程](../../.github/workflows/release.yml) 现复制两份指南并在解压后逐字节比对。[离线文档检查](../../tests/agent_context.py) 校验指南的相对链接，[会话测试](../../tests/mcp_session.py) 核对两个客户端读取的内容及参数校验。

合并核对时基线为 `main` 的 `76ba1b0`。Windows 通过 99 项常规 Rust 测试、2 项额外集成、44 个业务脚本、两段离线转写、4 份续作成片解码、格式、严格 Clippy 和 21 个 JS 语法检查。WSL Ubuntu 通过 98 项常规 Rust 测试和全部 22 个 Linux CI 脚本，含 `director_cli.py`。两端还用调试程序在隔离目录演练了压缩、解压和包内检查。测试使用本机素材和模拟服务，未调用真实模型、上传素材或发布成片。以上本机检查不代表已经发布发行包。

## 2027-01-01　去掉重复的授权确认

从 `0233ef1` 续做。网页、CLI、MCP 和 HTTP 的素材导入、分析、合成、工程包、导出与分发不再要求额外勾选。新发布包省略 `rights_confirmed`，已有记录仍可读取。客户端只为兼容旧脚本解析旧参数，传 `false` 也不会阻止操作。迁移时请同步更新服务和客户端，参见[旧脚本迁移](../DEVELOPMENT.md#导入分析与试剪)。

本机测量用 `study --local`，只合成时传 `targets: []`。模型操作按所选功能发送数据。`publish` 只打本地包，`dispatch` 的三种模式都会上传。排查分发问题时用[模拟表单](../../src/studio/distribution/tests.rs)复核账号、声明和重复提交保护。工程版本、批注版本和 ZIP 清单仍须匹配。

Windows 隔离测试通过常规 Rust 用例、两项额外集成测试、CLI 和 MCP 启动、工程包换库、浏览器分发和离线语音识别。没有调用真实模型或操作平台账号。后续若调整兼容层，先跑[会话测试](../../tests/mcp_session.py)检查旧布尔字段与错误类型，再用[工作台回归](../../tests/studio_smoke.py)检查模型请求和分发目标。
