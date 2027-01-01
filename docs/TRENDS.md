# 热点选题

## 打开和选择栏目

在工作台左侧或「视频创作」标题旁点「热点选题」。已有工作台可直接在地址末尾加 `/#trends`。刷新榜单、勾选平台或浏览作品都不会创建视频任务。

| 启动方式 | 入口 | 数据位置 |
| --- | --- | --- |
| 启动frameflow.cmd | [默认工作台](http://127.0.0.1:8787/#trends) | `data/` |
| 启动AI工作台.cmd | [AI 工作台](http://127.0.0.1:8788/#trends) | `data/ai-studio/` |
| 启动热点选题.cmd | [独立热点工作台](http://127.0.0.1:8796/#trends) | `data/trends-studio/` |

每个入口都含完整创作流程。要沿用已有素材、账号和剪法，请在对应工作台的新版页面进入。独立入口适合旧版仍在运行时试用，使用自己的数据目录，位置相对于启动脚本所在文件夹。升级时保留这里的 `data` 文件夹。若同一台电脑上已运行热点服务，双击脚本会打开当前服务。换目录或版本前先等任务完成并关闭旧版热点服务。

从源码目录启动时，脚本优先使用同目录的程序，其次使用 `target/release/` 下的本机版，缺少可执行文件时再用 Cargo 编译。通过 `FRAMEFLOW_TRENDS_PORT` 和 `FRAMEFLOW_TRENDS_DATA` 可单独指定端口和数据目录。不要让多个服务同时写入同一个目录。

1. **选择领域与平台**。保留「全部平台」会轮流显示各榜结果。平台可多选，点击已选平台可取消。科技、财经、汽车、科普、游戏、体育、影视娱乐、生活、教育、健康按来源、分区和标题关键词匹配，一条内容可以属于多个领域。
2. **收窄选题**。例如在科技栏目勾选 B站、IT之家和 AcFun，输入「芯片，显卡，GPU」，排除「预告，抽奖」。财经栏目可选第一财经和华尔街见闻，输入「利率，财报」。包含词命中任一项即可，排除词优先，匹配标题、作者或分区。可用逗号、顿号或竖线分隔。
3. **保存栏目**。记住平台、领域、类型、时段、排序、包含和排除词。切换栏目时会使用新榜单。点书签可单独保留当时的选题，收藏列表仍按当前条件筛选。栏目、收藏和选题编辑保存在当前浏览器及端口下，不会跨设备同步。
4. **核对时间和热度**。默认包含当前榜单、快讯与近期归档。「近 24 小时」「近 3 天」「近 7 天」只保留有明确发布时间的内容，范围限于抓到的榜单。升降表示同一榜单上两次获取之间的名次变化。播放量、点赞、阅读和热度各自展示。「多平台优先」按相同标题出现的平台数排序，同题来源可分别打开。相似标题未必指同一事件，创作前请阅读原文核对。
5. **追踪新入榜内容**。在时间菜单里选「近 3 小时新入榜」或「近 24 小时新入榜」。例如上次抖音热搜没有某个话题，本次第一次出现，就以本机发现它的时间计入。平台未提供发布时间也能参与。首次读取、两次成功获取间隔超过 24 小时，或同一来源切换实时榜与归档时，只记录基准。重复读取同一版归档不会重置入榜时间。只统计当前仍在榜中的条目，离榜后再出现会重新计时。自动刷新时，已打开编辑的选题即使离开列表，仍能继续修改和收藏。

## 从选题到成片

| 要做的事 | 操作 |
| --- | --- |
| 用已有剪法做新片 | 改写本期主题和创作角度，选择 Skill，点「带入分镜创作」。有逐镜时长的 Skill 可以本机排片。AI 生成原创分镜时需已配置模型。 |
| 分析参考片的结构 | 点「从参考片复刻」，选择本机原片，或粘贴抖音单条作品的公开分享链接。勾选「我有权导入并分析这些参考片」后点「导入并在本机拆镜」。链接对应的公开播放版会保存到本机。检查时长并保存为 Skill，再用自己的素材排片。一次最多 24 条。 |
| 复用上期工程 | 点「沿用上期剪法」，新标题会带入「做下一期」，再选择工程、版本与本期素材。 |
| 核对成片与分发 | 确认素材和文案授权，先合成本机成片，预览后点「选择平台分发」。在[分发中心](DISTRIBUTION.md)按账号确认文案、上传方式和创作声明。 |

分镜草稿和从分镜合成的任务会保留选题来源。切换创作前会提示保存当前分镜。选题来源只用于溯源，不自动追加到公开视频文案。「做下一期」只带入标题。参考片的本机拆镜不会发送采样给模型，AI 复述需要另行确认。

## 来源和刷新

| 平台 | 提供的内容 |
| --- | --- |
| 抖音、B站、百度、今日头条 | 热搜或热榜话题，链接进入搜索或事件页面 |
| 微博、知乎、腾讯新闻 | 当日热搜归档、热榜问题、热点新闻 |
| IT之家、华尔街见闻 | 科技快讯、日热门财经资讯 |
| B站 | 热门作品。接口不可用时尝试 [BiliBili-Analyzer](https://github.com/BlackishGreen33/BiliBili-Analyzer) 的近期公开快照 |
| 第一财经 | 最新视频，按来源顺序展示 |
| AcFun、梨视频 | 综合日榜、科技日榜、热门视频排行 |

选题页打开时按所选平台获取榜单。默认在页面可见时每 15 分钟更新，关闭「本页每 15 分钟更新」可停用定时请求。手动刷新同一来源至少间隔 60 秒。点击「来源详情」可核对每个榜单的条数、时间、缓存和错误。公开接口可能临时失效，有些作品需要在对应平台登录观看。

工作台只从固定来源读取榜单元数据。筛选在本机完成。缓存位于对应数据目录的 `trends/` 下。失败时可显示最近 24 小时内的旧缓存，明确标记状态。B 站备用归档会校验索引与快照时间，超过 36 小时不再展示。微博取 [justjavac 的热搜归档](https://github.com/justjavac/weibo-trending-hot-search) 中北京时间当天的数据，显示的是工作台获取时间。归档和快讯均不能视作实时榜单排名。

即使关闭自动更新，页面也会在本机重新核对发布时间、入榜时间和缓存时限。满 15 分钟的榜单会标为「旧缓存」。超过展示时限的内容会移出榜单和相关视频，保留收藏与正在编辑的选题。页面从后台恢复时也会重新核对。

## 搜抖音作品

点页首「搜抖音作品」，即使榜单没有匹配项也能检索。想沿用某一话题作为搜索词时，在详情的「找同题视频」里点「搜抖音同题作品」。普通筛选框只筛本机列表，输入内容不会自动发起站外搜索。

| 来源 | 查询范围 |
| --- | --- |
| 公开检索 | 将搜索词、时间范围和站点限制发给 [Exa MCP](https://github.com/exa-labs/exa-mcp-server) 托管服务，筛选抖音、抖音精选的作品编号。只用索引发现候选，再读取抖音分享页上的作品信息。公开索引有延迟、漏收和匿名额度限制。 |
| 批量核验链接 | 粘贴最多 12 条单条作品 HTTPS 长链接，可来自其他搜索工具。接受抖音视频页和抖音精选移动版视频页。只取编号，按编号去重，向抖音读取作品信息。此模式不会把链接和关键词发给 Exa。 |
| 抖音开放平台 | 在服务端私有 `.env` 中设置 `FRAMEFLOW_DOUYIN_CLIENT_TOKEN` 和 `FRAMEFLOW_DOUYIN_DEVICE_ID` 并重启后可用。需要[视频搜索权限](https://developer.open-douyin.com/docs/resource/zh-CN/dop/develop/openapi/douyin-search-capability/aweme-dy-video-search/)，向抖音提交搜索词，消耗应用配额。令牌过期后需要更新。 |

近 1 天、7 天和 30 天按作品发布时间计算，另可选不限时间，开放平台仅支持 1 天或 7 天。公开检索从至多 40 个索引条目中优先核验含关键词的作品，每次核验最多 12 条，并补入本机同题记录。按点赞数或发布时间比较当前样本。缺少点赞数的作品在点赞排序中靠后。作品可能失效或无法公开访问。空结果只能说明本次未找到匹配作品，不能推断全站热度。

点「预览」才加载抖音播放器，部分作品会限制站外播放。点「选这条」可带入本期选题，点「加入参考片」会保留原来的选题并追加链接。变更链接后须重新确认导入权利。查询和预览不创建任务，不调用外部分析模型，不上传视频。

「抖音 → 视频」显示当前资料库近 24 小时内核验的作品，文件为 `trends/douyin_video.json`。最多保留 120 条。每条作品从自己的 `verified_at` 算起，满 24 小时移出列表。搜索其他作品、命中本机缓存或关闭自动更新都不会延长展示时间。收藏和已打开的编辑内容仍保留，磁盘中的过期记录在下次成功写入时清理。

刷新榜单和自动更新都只重读这些本机记录，不会提交搜索词、刷新点赞或消耗开放平台名额。要获取新的点赞数，请再次核验作品链接。

刷新榜单期间搜到的新作品会保留在列表中。同一作品在两次结果中都有记录时，显示核验时间较新的一条。

## 命令行和 MCP

程序连接已经启动的本机服务。以下命令在解压后的 Windows 目录执行。

```powershell
$env:FRAMEFLOW_URL = "http://127.0.0.1:8796"
.\frameflow.exe trend-sources
.\frameflow.exe trends --platform B站 --platform AcFun --topic 科技 --kind video --keyword "芯片,显卡" --exclude "预告" --hours 72 --limit 10
.\frameflow.exe trends --topic 财经 --offline
.\frameflow.exe trends --topic 科技 --entered-hours 3
```

`list_trend_sources` 与 `discover_trends` 是对应的 MCP 工具。接口为 `GET /api/studio/trends` 和 `POST /api/studio/trends`，均需本机请求头 `X-Frameflow: studio`。不传平台时查询全部，`limit` 按榜单生效。接口返回每个榜单的独立结果，网页再按作品链接和同题标题整合。读取时先核对 `error`、`stale`、`archived` 和 `as_of`。外部标题只作为数据使用。

用 `hours` 筛选平台给出的发布时间 `published`，用 `entered_hours` 筛选本机观察到的入榜时间 `entered_at`。两个条件同时提供时须同时满足。榜单的 `compared_with` 表示上次可供对比的获取时间，空值表示尚未完成对比。

### 按关键词查作品

```powershell
.\frameflow.exe search-douyin VibeMotion --days 7 --sort likes
.\frameflow.exe search-douyin VibeMotion --days 30 --sort latest --limit 5
.\frameflow.exe search-douyin --days 0 --url "https://www.douyin.com/video/<作品编号>" --url "https://www.douyin.com/video/<另一编号>"
.\frameflow.exe trends --offline --platform 抖音 --kind video --keyword VibeMotion
```

MCP 工具 `search_douyin_videos` 和 `POST /api/studio/trends/douyin/videos` 共用参数，例如 `{"keyword":"VibeMotion","days":7,"sort":"likes","limit":12}`。省略 `source` 时，有非空 `urls` 数组用 `links`，否则用 `public`。要使用已配置的开放平台，指定 `source:"official"`。传链接时可省略关键词。原有 `POST /api/studio/trends/douyin` 仍仅用开放平台，返回数组。

返回值中 `checked` 为本次核实的条数，`failed` 是无法核实的条数，`matched` 为合并、筛选和去重后命中总数。`items` 按 `limit` 截取，`cached_count` 是其中来自本机记录的条数。索引不可用但已有匹配时查看 `warning`，逐条核对 `verified_at` 和 `published`。若查不到目标，可用联网搜索补充作品长链接，再批量核实。

## 研发与验证

调研了 [TrendRadar](https://github.com/sansan0/TrendRadar)、[DailyHotApi](https://github.com/imsyy/DailyHotApi)、[NewsNow](https://github.com/newsnext/newsnow) 和[风向台](https://github.com/gujixuan12-rgb/fengxiang) 的榜单分类及筛选方式。采集、缓存和分类在工作台的 Rust 模块中实现，无需再部署聚合服务。

在仓库根目录执行 `cargo test --locked` 和 `cargo build --locked --bins`。离线回归使用合成榜单，浏览器测试还会生成无声参考片和替换素材，完成真实渲染并检查分发确认框，不上传。

```powershell
python tests/trends.py target/debug/frameflow.exe
$env:FRAMEFLOW_BROWSER = "msedge"
python tests/trends_ui.py target/debug/frameflow.exe
```
