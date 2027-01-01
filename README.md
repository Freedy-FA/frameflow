# frameflow

[![构建与测试](https://github.com/Freedy-FA/frameflow/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Freedy-FA/frameflow/actions/workflows/ci.yml)
[![M8ven Score](https://m8ven.ai/badge/mcp/freedy-fa-video-workbench-zyudwy?v=114d9789a243543b747cf3003cd121a1)](https://m8ven.ai/mcp/freedy-fa-video-workbench-zyudwy?s=readme)
[下载发行版](https://github.com/Freedy-FA/frameflow/releases/latest) · [从源码运行](#从源码运行) · [剪口播](#把一段口播剪到-30-秒) · [做下一期](docs/EPISODES.md) · [CLI 与 MCP](docs/DEVELOPMENT.md) · [MIT 许可](LICENSE)

frameflow 是 Freedy-FA 用 Rust 独立开发的本地视频工作台。你可以在浏览器里按文字稿剪口播，把上期的节奏用到新素材上，再将同一版导出为竖屏、方形和横屏视频。**本机剪辑、试剪对比和导出都可以离线完成，无需模型密钥。**

![frameflow 时间线编辑器，左侧为海岸插画素材，中央为成片预览，右侧为按口播句组生成的试剪建议，下方为七段时间线](docs/frameflow-editor.jpg)

*用内置海岸插画和示例字幕试剪。要求保留「灯塔」，38 秒的时间线得到一版 29.6 秒的建议。应用前可以逐组调整。*

## 选择启动方式

**用 Agent 剪视频**时，在 Codex 或 DeepSeek Harness 中打开项目根目录，即可发现 [Frameflow 操作 Skill](.agents/skills/frameflow/SKILL.md)。在 Codex 里可以直接说「`$frameflow` 把《海边》试剪到 30 秒，保留『灯塔』，先别写入工程」。

操作视频前先启动 `frameflow serve`，用 `health` 确认资料库。只有程序时，可用 `frameflow agent-skill` 或 MCP 工具 `get_agent_skill` 离线读取同一份指南。[接入方法和从导入到交接的示例](docs/AGENT.md)

- **MCP**　用 `suggest_edit` 生成建议，把同一个 `proposal_id` 传给 `get_timeline` 查台词、`preview_timeline` 看画面、`edit_timeline` 预检和应用。[逐步示例](docs/TIMELINE.md#agent-查字幕和核对试剪) · [长字幕处理](docs/TIMELINE.md#在同一-mcp-会话里处理长字幕)
- **画面批注**　按 `R` 圈选画面，点起点、中间或末帧查看字幕和叠层。点击时间线上重叠的批注可逐条选择，搜索 `#03` 可按固定编号查找。片段移位后可核对原素材的新位置。Agent 用 `get_timeline` 查批注，`review_timeline` 记录进度。[批注交接](docs/TIMELINE.md#用视觉批注交接画面问题)
- **核对旧版**　在「版本」里点「合成预览」直接回看。Agent 用 `view:"versions"` 找到命名版本，再带 `saved_revision` [查台词或抽帧](docs/TIMELINE.md#只读核对命名版本)。想保留当前剪法再从旧版继续剪，可用 `branch_timeline` [另存工程](docs/TIMELINE.md#从命名版本另存工程)。
- **CLI**　用 `list --summary` 查任务，`timeline apply --dry-run --summary` 预检。导出时加 `--wait` 获取成片路径，超时后用任务编号继续等。[时间线命令](docs/TIMELINE.md#cli-与-mcp) · [查询、等待与错误恢复](docs/DEVELOPMENT.md#agent-查询和等待任务)
- **换会话和交接**　[重新打开已保存的试剪](docs/TIMELINE.md#换会话继续试剪)时，用 `read_edit_trials` 的 `summary:true` 获取新编号。导出后用 `save_handoff` 或 `timeline handoff` [保存字幕和多画幅交接包](docs/EPISODES.md#用-agent-保存交接文件)。

| 你想做什么 | 如何开始 |
| --- | --- |
| 体验上图的整句剪辑、动作标记与换机重连 | 按下方步骤运行 `main` 分支源码 |
| 使用预编译程序 | [下载对应平台的发行包](https://github.com/Freedy-FA/frameflow/releases/latest)，解压到可写目录。发行版功能以对应版本说明为准 |
| Windows x64 新版程序 | 双击 `frameflow.exe`，或运行 `启动frameflow.cmd` |
| Linux x64 或 Apple 芯片 Mac 新版程序 | 在解压目录运行 `./frameflow` |

> **旧版提示**　`v0.1.0` 发行包尚未包含时间线功能，启动程序仍叫 `video-workbench.exe`（Windows）或 `./video-workbench`（Linux 和 macOS）。该版本的 `frameflow` 只提供命令行功能。

分析和渲染需要 **FFmpeg**，请确认 `ffmpeg`、`ffprobe` 在命令行中可用，并支持 `libx264`。烧录中文字幕还需要 `libass` 和本机中文字体。

### 从源码运行

安装 Rust stable。Windows 使用 MSVC 工具链时，还需要 Visual Studio Build Tools 的「使用 C++ 的桌面开发」组件。

```sh
git clone https://github.com/Freedy-FA/frameflow.git
cd frameflow
cargo run --locked
```

直接运行 `frameflow` 或 `frameflow serve` 都会启动工作台。已有的 `frameflow health` 等命令继续连接运行中的服务。

保持终端打开，访问 [http://127.0.0.1:8787](http://127.0.0.1:8787)。首次运行可以点首页的 **「试剪示例」→「同时播放」**，对比同一组海岸插画的两种节奏。预览为静音短片，无需准备素材。

工作台默认只监听本机，任务和素材存放在运行目录的 `data/`。Windows 下的 `启动AI工作台.cmd` 使用 [8788 端口](http://127.0.0.1:8788) 和独立的 `data/ai-studio/`。如果找不到先前的工程，先检查端口和数据目录。升级前请备份数据，并避免两个服务同时写入同一目录。

## 把一段口播剪到 30 秒

以一段超过 30 秒、提到「灯塔」的口播为例。换成你自己的视频时，把关键词改为文字稿里实际说过的词。

1. **准备文字稿。** 从首页「剪口播」导入视频。在「文字稿」导入 UTF-8 SRT，或使用[本机语音识别](docs/TIMELINE.md#可选的离线语音识别)。
2. **把相关台词放在一起。** 展开「口播分组」，勾选相邻的两行，点「一起剪」。这样问题和回答会一起保留或一起移除。要让它们一定出现，再选其中一行点「设为必留」。字幕仍然分行显示。
3. **生成建议。** 点「按组试剪」，输入 `压缩到30秒，必留「灯塔」`。有跟随画面的拟音时，开启「联动剪除」。若必留内容超时，工作台会列出冲突行和需增加的时长。
4. **先听剪口，再看全片。** 点「预览建议」，从「首尾与剪口」切换到「完整播放」检查上下文。自动分组依靠标点和字幕间隔，边界不合适时可手动调整，或用整句版 SRT 校准。

想比较两种剪法，可以分别用「按口播句组剪」和「按字幕行剪」保存试剪方案。在「剪辑助手 → 试剪方案」里选两版，点「对比两套方案」，按 `A` 或 `B` 切换试听。确认后再应用或另存工程。

## 从热点开始

在工作台打开[热点选题](http://127.0.0.1:8787/#trends)，或双击 `启动热点选题.cmd` 进入[独立热点工作台](http://127.0.0.1:8796/#trends)。选择「科技」「财经」等领域，再选一个或多个平台。点「保存栏目」记住这组筛选。页面在前台时每 15 分钟检查更新。时间菜单可以分别查看近期发布和本机发现的新入榜内容。

要找抖音单条视频，点「搜抖音作品」，输入关键词，选发布时间和点赞或时间排序。也可执行 `frameflow search-douyin VibeMotion --days 7 --sort likes`。默认使用 Exa 公开索引查找候选，在抖音核实作品。遇到漏收，可选「批量核验链接」。结果可在工作台内预览，并保留在「抖音 → 视频」中 24 小时。

选中一条内容，核对原始链接，修改主题和创作角度。可以直接套用 Skill，也可以点「从参考片复刻」，用已授权的原片在本机拆镜。排好素材并合成后，在「选择平台分发」里核对账号和文案。[来源、缓存与命令行用法](docs/TRENDS.md)

## 按任务查找

| 任务 | 操作与文档 |
| --- | --- |
| 剪掉口误、加逐词高亮、保留原声换画面 | [时间线剪辑](docs/TIMELINE.md) |
| 用 Agent 给工程加旁白或配乐 | [导入音频并试剪](docs/TIMELINE.md#导入旁白和配乐)，CLI 用 `import-audio`，MCP 用 `import_audio` |
| 复用上期的片头、字幕样式、调色和专名 | [做下一期](docs/EPISODES.md)，用新素材创建独立工程 |
| 把一条片子的节奏存成模板 | [视频 Skill](docs/CREATION.md#视频-skill-工作流)，可选原工程分段、画面切点或带镜内帧偏移的动作标记 |
| 把主题或脚本做成火柴人动画 | 使用[火柴人导演 Skill](.agents/skills/directing-stickman-videos/SKILL.md)，或在首页打开「火柴人导演」 |
| 试剪火柴人动画 | 在「Skill 库」搜索「火柴人」，[打开 16 秒的动画分镜](docs/CREATION.md#火柴人白板讲解)，或从素材库单独选用动作 |
| 给参考镜头换上自己的素材 | [匹配素材与静音粗剪](docs/CREATION.md#按参考节奏制作粗剪) · [在线素材与授权](docs/ONLINE_MATERIALS.md) |
| 交付多个画幅或换一台电脑剪 | [成片、字幕和交接表](docs/EPISODES.md#草稿和交接) · [附源素材重连](docs/EPISODES.md#换机继续剪) |
| 做封面、整理文案、上传和查回执 | [本地打包](docs/CREATION.md#从分析到交付) · [分发中心](docs/DISTRIBUTION.md) |
| 从命令行或其他工具操作 | [配置、CLI、MCP 与测试](docs/DEVELOPMENT.md) · [时间线接口](docs/TIMELINE.md#本机接口) |

- [热点选题](docs/TRENDS.md)支持从 12 个平台的 14 个榜单和本机抖音作品记录中找话题和作品。按领域、平台、关键词保存栏目，再带着来源做分镜、复刻参考片节奏或沿用上期剪法。
- [MotionHarness 内化说明](docs/MOTIONHARNESS.md)记录统一时间、先提案后写入、带坐标画面批注和本机版本恢复的设计落点。

## 交接和隐私

- **只交成片**时，普通交接 ZIP 提供视频、工程快照、镜头表、动作标记、音轨映射和核对单。有主轨台词时还会包含 SRT。
- **换机继续剪**时，在「版本」点「打包当前版」或「打包这版」，无需渲染。接收方在工程库点「重连工程或交接 ZIP」创建独立工程。包内包含引用的完整源文件，剪掉的部分和隐藏轨道也可能在内。分享前请核对清单、授权与隐私。[打包与离线校验](docs/EPISODES.md#换机继续剪)
- 导入公开链接、检索在线素材、调用模型和平台分发会访问对应的外部服务。使用模型前请核对[会发送的画面、音频及文字](docs/CREATION.md#音频与隐私)。导出或本地打包不会自动上传。

## 反馈与贡献

**接手源码开发**时，先读仓库根目录的 `AGENTS.md`，再从 `docs/dev/MAP.md` 找到要改的模块和对应测试。参见[开发与交接入口](docs/DEVELOPMENT.md#接手开发)。

[报告问题或提出建议](https://github.com/Freedy-FA/frameflow/issues/new/choose)时，请附上系统版本、复现步骤和脱敏后的错误信息。请勿上传 `.env`、模型密钥、账号资料或完整的 `data/` 目录。

欢迎在分支上修改，按照[验证指南](docs/DEVELOPMENT.md#验证)运行相关测试，再[提交 Pull Request](https://github.com/Freedy-FA/frameflow/compare)。请说明解决了什么问题，以及如何复现和验证。
