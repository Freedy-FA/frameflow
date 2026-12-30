# Frameflow 视频工作台

Frameflow 是由 Freedy-FA 独立开发的原创视频工作台，采用 Rust 编写，在本机运行。它保存本地素材和任务，在本机分析镜头、生成常用画幅，支持本地打包，也可通过内置分发服务将成片上传到选定的创作者平台。

## 下载与启动

[下载适用于 Windows、Linux 或 macOS 的预编译包](https://github.com/Freedy-FA/video-workbench/releases/latest)。解压到可写目录，视频分析和渲染需要另行安装带有 `ffprobe` 和 `libx264` 的 FFmpeg。

- Windows x64 用户解压 ZIP 后双击 `启动Frameflow.cmd` 或 `video-workbench.exe`。启动后可直接打开[分发中心](http://127.0.0.1:8787/#distribution)或[分发记录](http://127.0.0.1:8787/#deliveries)。
- Linux x64 和 Apple 芯片 Mac 用户解压对应的 `.tar.gz`，进入解压目录，在终端运行 `./video-workbench`。

保持终端窗口打开，在浏览器访问 <http://127.0.0.1:8787>。任务和文件默认保存在运行目录的 `data` 下。升级前请保留这个目录。包内也包含命令行工具 `frameflow` 和 MCP 服务 `frameflow-mcp`。

Windows 也可以双击 `启动AI工作台.cmd`，使用独立的 `data/ai-studio` 目录和 8788 端口。启动后可直接打开[分发中心](http://127.0.0.1:8788/#distribution)或[分发记录](http://127.0.0.1:8788/#deliveries)。同一台机器上切换版本时，请先等当前任务完成，关闭旧版服务，再从新版所在目录启动。

## 反馈与贡献

- [提建议或报告问题](https://github.com/Freedy-FA/video-workbench/issues/new/choose)。欢迎分享你在剪辑、选封面或打包时遇到的具体问题，以及希望怎样改进。报告故障时请附上系统版本、复现步骤和去掉个人信息的报错内容。
- 想直接改代码，可以先 Fork 仓库，在新分支上完成修改，运行文末的验证命令，再[提交 Pull Request](https://github.com/Freedy-FA/video-workbench/compare)。请说明改动解决了什么问题、如何验证。

## 当前能力

- Axum 本机服务和中文网页，默认只监听 `127.0.0.1:8787`。
- 导入本地视频，任务、文案、分析结果和渲染文件保存在配置的数据目录。
- 支持批量粘贴抖音公开作品短链接、作品网址或完整分享文案。工作台获取公开播放版并导入本机，可在任务里预览或下载。
- AI 逐片复述，可按采样时间回看。将多片的共通手法编辑成视频 Skill，换主题后直接用于分镜、节奏和成片调色。
- Rust 按画面色差、变化面积和连续帧判断镜头边界，生成 JSON、Markdown 和 HTML 报告。FFprobe 读取媒体信息，FFmpeg 解码、采样和提取关键帧。
- 分析后按镜头找替代素材。可批量导入视频和图片、检索 Wikimedia Commons 或 Pexels、自动匹配本机素材，按参考节奏生成独立的静音粗剪。
- [时间线剪辑](docs/TIMELINE.md)支持拖动裁剪与排序、变速、镜头运动、转场、画中画、字幕及混音。网页、CLI 和 MCP 共用 Rust 工程与撤销记录。
- FFmpeg 将本地视频渲染为竖屏、方形或横屏版本。
- 在任务内预览视频，按秒定位，从当前帧截取 3:4 和 4:3 封面。两张封面支持独立选图、取景和移除。
- 打包时一起保存文案和话题，导出视频、已选封面、`caption.txt` 和 `manifest.json`，可分别下载。打包后可复制包内文案并打开抖音创作者中心。
- [分发中心](docs/DISTRIBUTION.md)支持八个平台，可为同一视频设置不同账号的文案、取消排队、上传后人工确认、保存草稿或自动发布，并按账号核对回执。无需额外启动分发服务，也无需配置分发令牌。

## 做下一期

首页点「做下一期」，选择上期工程、命名版本或已导出的成片。填新标题，选本期口播视频、独立录音或 SRT，点「核对本期内容」。时间码、声音来源和沿用范围都确认后，再点「创建独立工程」。首次剪辑可直接点「剪口播」。

- **只沿用剪法**　保留画幅、剪辑节奏、调色、转场、字幕样式和栏目专名。正文换成新素材，清空旧台词、配画、附加音轨、简介和话题。需要旧片头尾时先核对内容。「另存工程」仍用于完整复制同一期。
- **只改相关台词**　在「文字稿」逐句校对专名。素材库点「选段 → 标记这段」保存原片入点、出点和动作说明。下期点「找镜头」试配，口播照常播放。没有合适画面时可标为待补拍。
- **同一版交多种画幅**　导出时可加选方形、竖屏或横屏。每条成片可直接下载同版字幕、镜头表、动作标记、音轨映射、核对单和工程 JSON，无需选择发布平台。

固定栏目可以选好命名版本或成片，在「正文剪法」下方点「把这套剪法存为常用起点」。下次打开「做下一期」，直接选栏目名称即可。按句配画时可补入关键动作前后的原片，标记过长则先核对保留范围。多画幅全部完成后，可一次下载含 MP4、字幕和交接文件的 ZIP。

使用分镜的作者可从「分镜草稿与版本」找回已保存的分镜，点「做下一期」沿用每镜时长、调色和画幅。详见[续作、回退与交接](docs/EPISODES.md)。

## 时间线剪辑

1. 从[本机剪辑工程库](http://127.0.0.1:8788/#timeline)、任务卡或已配齐素材的分镜进入。可在素材库按次序勾选多段，也可先「选段」再「识别镜头」，只加入需要的部分。
2. 按空格实时播放，`S` 分割，`I`、`O` 标出选区，`M` 添加标记。片段属性支持画面适配、镜像、调色、转场和运镜关键帧。画中画和标题可在画布上拖动。
3. 在「文字稿」中导入 SRT 或用本机 Whisper 识别主轨。点「剪词」可选中口误，拖选波形并试听剪后衔接。勾选台词，点「按句组片」调序、重复或删减。也可以让剪辑助手执行 `按第3、1、2句组片；全片叠化；金色字幕`。先「即时对比」再应用。按 `Ctrl+Z` 可整组撤销。
4. 给口播配画面时，点素材缩略图上的「＋」，在「文字稿」勾选台词后点「配画面」。可以按素材名匹配、按选择顺序排列或按标记卡点。逐句对比和替换，确认后再应用，原声和字幕继续播放。
5. 在「叠加轨道」添加动态标题或录制旁白。选中配乐，点「检测并试排标记」逐个试听重音。也可让助手执行 `按标记生成章节` 或 `配乐避让`。
6. 打开「版本」保留不同剪法，可对比、恢复或另存工程。切换「精确合成」核对转场、字幕和混音。导出生成独立 MP4 任务，也可下载混音 M4A、字幕 SRT 或工程 JSON。换机剪辑可在成片卡下载「附源素材 ZIP」，再从时间线首页「重连交接 ZIP」。包内包括未剪入的部分和隐藏轨道，分享前请核对授权与隐私。

**整句剪辑，分行显示**　打开「文字稿 → 口播分组」，勾选相邻字幕点「一起剪」。想让一组一定出现，再选其中一行点「设为必留」。有整句版 SRT 时，可用「映射原稿 SRT」校准边界。分组会保留短行、组内停顿和逐词高亮。

点「按组试剪」，输入 `压缩到30秒，必留「灯塔」`。先听首尾和剪口，再切到「完整播放」检查上下文。也可切换到「按字幕行剪」逐行取舍。「保存试剪方案」会保存本轮分组和必留项。详见[对话试剪和命令行示例](docs/TIMELINE.md#按台词和时长多轮试剪)。

保存两套方案后，打开「剪辑助手 → 试剪方案」，选好 A、B，点「对比两套方案」。台词对照表会列出两版共有和各自独有的句子。点时间码定位，按 `A` 或 `B` 切换，再选一版继续试剪或另存工程。[查看对比规则](docs/TIMELINE.md#直接对比两套方案)

「文字稿 → 批量剪词」能找出语气词、连续重复词和指定词，逐处试听后整组应用。「字幕样式 → 本机逐词高亮」会让字幕随口播变色。未配置语音模型时仍可用波形手动定切点、设置高亮，或用工程里已有的高亮时间试剪。

详见[操作、时间线格式与命令行示例](docs/TIMELINE.md)。

## 视频 Skill 工作流

**直接看两种剪法**　在「创作起点」的参考片列表为空时，点「用示例试剪」。七张原创海岸插画会加入本机素材库，重复打开会复用已有文件。工作台自动排出 9 秒的「节拍快剪」，并用另一项 Skill 生成对照预览。点「同时播放」比较两个版本，或选其他 Skill 后点「生成对照预览」。整个示例无需模型。若已有分镜，直接从「分镜与素材」点「换 Skill 试剪」即可保留当前工作。

**保留素材换风格**　在试剪窗口选「节奏和调色」或「仅调色」，也可以单独选用 Skill 的画幅。镜头数不同时，工作台按原时长表的相对切点重新分配时间，保留现有分镜数量、顺序、画面提示和台词。连续使用同一视频的相邻区间会联动调整入点。展开「逐镜对比时长与入点」核对结果，素材不足时可改用「仅调色」。两版预览使用本机 FFmpeg，输出为原尺寸的 1/3、30 fps，不含声音和字幕，不生成成片任务。应用后可点「撤销换风格」恢复上一次的节奏、入点、画幅和 Skill。替换过素材的镜头会保留新素材的入点。

**先试剪一条 9 秒短片**　在「AI 视频创作」选「节拍快剪」→「按节奏排片 · 本机」。勾选素材授权，点「选素材排片」，选一段至少 9 秒的视频，或按顺序选七张照片。工作台按 1、1、0.5、0.5、1、2、3 秒排成七镜，套用鲜明调色。核对入点和画面后确认素材授权，点「开始合成」。这条路径默认不调用模型，素材原声静音。想调整原声、加文字或画中画，可进入时间线剪辑。

**用 AI 写新主题**　选「悬念科普」「节拍快剪」「生活纪实」或自己保存的 Skill，填写主题，点「AI 生成原创分镜」。每个 Skill 的彩色条按镜头时长分段。生成分镜需要文本或视觉模型。

**从参考片学习**　先确认授权，粘贴多条分享文案或选择本机视频。点「本机拆镜与测音」可只看镜头、平均电平、峰值、弱声比例及估计脉冲。点「AI 复述并提炼 Skill」会把采样信息发给配置的模型。逐片点时间回看原视频，核对复述，再点「编辑并保存为 Skill」调整规则、调色、默认画幅和借鉴方式。

**以后再看复述**　复述页点「保存复述」，本机数据目录的 `studies/` 会保存逐片文字、声音观察、片名、任务编号、采样时间和当时的风格分析。「复述记录」可搜索、重开或删除，打开时不调用模型。查看原画面仍需要本机原片。删除记录不会删除原片、当前浏览器草稿或保存的 Skill。手动保存前，复述只存于当前浏览器草稿中。

**本机提炼节奏**　从已有任务选择时间线成片，点「用本机分析创建 Skill」。可按「原工程分段」复用导出时的镜长，选「动作标记」一并保留镜号、镜内帧和标签，或在本机拆镜后选「画面切点」。外部视频需先拆镜。三种来源的数字含义不同，连续运镜里也可以有多个动作。草稿名称直接标出画幅、镜数和平均时长。

编辑 Skill 时可按 `1 / 15 / 按下按钮` 的格式添加动作。按该 Skill 逐镜排片后，镜数和时长与所选版本一致时，点「时间线剪辑」会带入标记。标记文字会写入导出的 `SKILL.md`，分享前请核对。

多条参考片会提供「综合」和单片时长表。综合模式按各片镜头数和总长的中位数确定规模，在相同镜头进度取相对切点的中位数，并调整到逐镜限制内。单片超过限制时可使用适配结果。AI 复述后保存 Skill 时也可选时长来源。已明确选择「逐镜对齐首片」时优先保留首片。时长可用空格、逗号或斜线分隔。

**跨项目复用**　「Skill 库」支持新建、搜索、选用、编辑、删除及导入导出 `SKILL.md`，内置示例可另存。将文件带到另一台工作台，点「导入 SKILL.md」，核对所有字段后再保存。支持 Frameflow 导出格式的 UTF-8 文本，最大 64 KiB。工作台只读取可见的创作字段，不执行文件中的命令、不访问链接，导入后会新建一份独立的 Skill，不覆盖同名记录。工作台不会自动安装到其他应用。

自定义内容保存在数据目录的 `skills.json`，包括开场、结构、画面、剪辑、口播、配乐建议、调色、可选的时长表和动作标记。原片、转写、逐片复述和本次主题不作为 Skill 字段持久化，保存前请核对规则。

选用已存 Skill 后不需再访问参考片。氛围或结构模式由模型重新设计镜头。选逐镜模式时，后端会强制应用时长表，合成时再次核对。原色保留素材的颜色，鲜明提高对比度与饱和度，柔和降低对比度与饱和度，黑白去除色彩。调色在本机 FFmpeg 合成阶段生效。成片记录保留当时的 Skill 版本和规则。

### 模型、素材与成片

1. 打开「模型设置」，填写 OpenAI 兼容接口根地址、API Key 和支持图片输入的模型 ID。选择可选的思考强度，先用纯色测试图验证视觉模型，再保存。文本模型留空时沿用视觉模型。只有选择强度后才会发送 `reasoning_effort`，服务商是否采用该值需以其返回信息为准。
2. 每批可混合 1–24 条抖音公开链接、本机原片或已有任务。公开播放源不可用、明确带水印的下载地址或时长不符时会停止该条导入。不能保证画面没有内嵌标识。成功项保留，失败链接留在输入框，可重试或移除。
3. 每片最多发送 6 张采样图、画幅、镜头时长、混音测量和抖音原声标注。每 6 片一组，大于一组时另调用一次文本模型合并风格。中断后可用同一浏览器和设置重试，继续使用已暂存的完整分组。失败组内的听辨、转写等可能重复计费。复述受采样覆盖范围和模型准确度影响。逐镜模式最多 30 镜、180 秒，每镜 0.25–30 秒。
4. 可编辑台词、分镜、时长和画面提示。用已获许可的本机素材、在线检索结果或生成素材填充镜头。支持批量补齐、逐镜替换以及调整视频入点。在线检索发送关键词，请逐镜核对来源及署名义务。使用模型和素材接口可能产生费用。生成和检索阶段请保持页面打开，分镜草稿暂存在该浏览器的本机存储中。
5. 可启用配音、字幕或导入背景音乐。提交合成后由本机服务在后台渲染出独立的 30 fps MP4。配音随镜头对齐，过长时提示精简。字幕依赖 FFmpeg 的 libass 和可用中文字体。参考片的画面、声音与封面不会自动混入成片。
6. 默认仅在本机预览。需要上传时，在「分发中心」添加账号，登录并检查发布页。在合成页选择成片去向，或从任务卡点「选择平台分发」。建议首次选「填好后人工确认」，核对平台页面后再提交。每个账号单独记录结果，登录过期、页面变化或结果未明时请先去作品管理核对。详见[内置分发服务](docs/DISTRIBUTION.md)。

### 音频与隐私

本机测量只分析前 180 秒的混合音轨，按单声道信号估计电平和脉冲。弱声为低于 −50 dBFS 的时间占比。人声、音效也可能产生周期性脉冲，速度可能出现倍频或半频。工作台不提供歌曲指纹识别或人声分离，原声标注来自分享页。配乐建议用于选择和安排有权使用的音乐，具体音乐需要另行导入。

默认不向模型发送原始音频。可独立勾选「同时转写口播」和「听辨 BGM」。转写将每片前 180 秒内的音频发到 `audio/transcriptions`，分析使用前 2400 字。听辨需支持 `chat/completions` 的 `input_audio`（MP3）及文本输出，使用音频模型独立请求。短片取连续音频，长片在前 180 秒内的开头、中间、末尾各取约 8 秒。无音轨或测得峰值不超过 −50 dBFS 时跳过两项。使用第三方模型可能涉及费用与数据留存，请核对服务商设置。

模型服务共用一个根地址与密钥。必需的聊天路径为 `chat/completions`，可选路径包括 `audio/transcriptions`、`audio/speech`、`images/generations`（返回 `b64_json`）和 `videos`（异步任务、状态及内容下载，单镜最长 12 秒）。模型名称由服务商提供，各项单独填写。配置存入数据目录的 `studio.private.json`，Windows 使用当前用户的 DPAPI 加密，Unix 文件权限为 0600。密钥不通过读取接口返回，更换地址不会转发旧密钥。不要分享私有配置或数据目录。

## 从源码运行

需要 Rust stable 与 FFmpeg（包含 `ffprobe`）。Windows 还需 Visual Studio Build Tools 的 C++ 桌面开发组件，以提供 MSVC linker。

```powershell
git clone https://github.com/Freedy-FA/video-workbench.git
cd video-workbench
# 如需调整数据目录等选项，可复制 .env.example 为 .env
cargo run
```

然后打开 <http://127.0.0.1:8787>。也可以使用 `cargo run --release` 启动优化版本。

Windows 也可使用仓库根目录的 `启动AI工作台.cmd`，独立监听 <http://127.0.0.1:8788>，数据目录为 `./data/ai-studio`。启动脚本先检查当前目录和本机发行版目录，再尝试从源码运行。两个端口使用不同的任务记录和配置。若 8788 已有支持分发中心的工作台在运行，再次启动会打开现有页面。

## 按参考节奏制作粗剪

1. 导入有权处理的参考视频，点「分析镜头」→「选素材与粗剪」。左侧按时间列出每个镜头，右侧并排显示参考关键帧与替代素材。
2. 在「批量导入」中添加自己的视频或 JPG、PNG。可填写来源或授权备注。文件保存在数据目录的 `materials/` 中，可跨任务复用。单个文件限额沿用 `UPLOAD_MAX_MIB`，图片最长边限 10000 像素，总像素限 4000 万。
3. 缺素材时，在「在线找素材」输入画面关键词，例如 `waterfalls`。Wikimedia Commons 视频和图片无需密钥。Pexels 视频搜索需要在 `.env` 设置 `PEXELS_API_KEY` 并重启。只有主动搜索时才会向素材站发送关键词，浏览器会加载结果缩略图，参考视频和关键帧留在本地。逐项查看来源页、许可、署名和改编条件再导入。搜索结果最多缓存 30 分钟，过期后重新搜索。
4. 点「自动匹配」填补空位。关键词会筛选本地文件名，不填则按画面色彩分布、画幅、可用时长匹配。它不识别物体或剧情。手选结果会保留，优先分配没用过的文件，长视频可以拆成互不重叠的区间。手动可以复用同一画面、调整入点。点「下个缺口」补齐其余镜头。
5. 「保存方案」会将关键词、素材和入点留在参考任务中。「导出镜头清单」也可导出未配齐的 JSON，作为补拍清单。重新分析导致镜头变化时，旧方案会清空，素材库和已经生成的粗剪保留。
6. 选画幅并点「生成静音粗剪」。每个镜头按参考时间边界取整至 30 fps，居中裁切，输出 H.264 MP4。图片保持到镜头结束。新任务只用所选素材，不带参考画面、音轨、文案或封面。在新任务里预览、选封面和打包，`manifest.json` 中的 `montage.clips` 会记录素材名称、时间、入点和来源。来源记录不能替代授权或平台要求的署名。

### 素材接口

| 方法和路径 | 用途 |
| --- | --- |
| `GET /api/materials` | 列出本机素材和 Pexels 是否已配置。用 `/api/materials/{id}/thumb` 或 `/preview` 获取缩略图或预览 |
| `POST /api/materials` | multipart，每次上传一个 `file`、`rights_confirmed=true` 和可选 `credit` |
| `POST /api/stock/search` | JSON 字段 `query` 和 `source`，支持 `commons_video`、`commons_photo`、`pexels` |
| `POST /api/stock/import` | 提交搜索结果的临时 `id` 和 `rights_confirmed=true`，返回本机素材和新的素材 ID |
| `POST /api/tasks/{id}/analyze` | 首次分析可提交 `{}`。已保存配素材方案时，须将核对过的任务 `updated_at` 原样传入 `expected_updated_at`。版本过期或缺少必需版本时返回 HTTP 409，不启动分析 |
| `POST /api/tasks/{id}/match-materials` | 提交方案，返回填补空位后的选择列表，不写入任务 |
| `POST /api/tasks/{id}/shot-plan` | 提交并保存方案，返回更新后的任务 |
| `POST /api/tasks/{id}/montage` | 用已保存的完整方案生成新任务。提交 `expected_updated_at`、`aspect`（vertical、square、landscape）和 `rights_confirmed=true` |

匹配和保存请求都包含参考任务当前的 `expected_updated_at` 和按分析顺序排列的 `choices`，每个镜头一条，例如 `{"index":1,"keyword":"sea","material_id":null,"in_seconds":0}`。已选择时填入本机素材 UUID。过期写入返回 HTTP 409。素材接口目前可通过网页或本机 HTTP 使用。

## 从分析到交付

1. 在任务卡上选择「分析镜头」。默认阈值 0.24、最短镜头 0.45 秒。短叠化通过对比连续六帧采样检测。快速运动也可能触发分段，可以调高阈值或增加最短时长。旧报告保留原参数。
2. 打开「制作封面」。可输入时间跳转，前后微调按分析得到的帧率估算，未知时按 30 帧/秒。浏览器无法解码视频时可直接选图。上传 JPG、PNG，每张上限 10 MiB，最长边 6000 像素、总像素 2400 万。与比例一致的图片保留原文件。截帧和裁切导出 1440×1920 或 1920×1440 的 JPEG。
3. 填写标题与简介，话题可用逗号或 # 分隔。选择平台、声明并确认发布授权。点击「保存并生成本地素材包」直接使用表单中的最新文案，缺少封面时可选择继续。
4. 在「核对打包内容」查看本次清单和位置。每次成功打包都会在 `data/packages/<任务 ID>/<版本 ID>/` 留下独立副本，旧版本占用磁盘空间。文案、封面变更或重新渲染成功后需再次打包。旧版清单仍可读取。

网页每 5 秒检查任务更新。未点保存的草稿仅在当前页面保留。不要让多个服务同时使用同一个数据目录。

## Agent interfaces

The `frameflow` CLI and `frameflow-mcp` server connect to the local HTTP service and use the same task store as the web interface. Start Frameflow with `cargo run`, then use the CLI in another terminal:

~~~powershell
cargo run --bin frameflow -- health
cargo run --bin frameflow -- list
cargo run --bin frameflow -- import .\\input.mp4 --rights-confirmed --title "Video title"
cargo run --bin frameflow -- analyze <task-id> --scene-threshold 0.24 --min-shot-seconds 0.45
# Local draft from an exported timeline. Review timing and marker text before saving.
cargo run --bin frameflow -- study <export-id> --local --source markers | Out-File -Encoding utf8 local.json
cargo run --bin frameflow -- save-skill local.json <export-id>
# Model-assisted study requires consent. Review the rules before saving them.
cargo run --bin frameflow -- study <task-id> <another-id> --model-consent | Out-File -Encoding utf8 study.json
cargo run --bin frameflow -- save-skill study.json <task-id> <another-id> --level story --aspect vertical
cargo run --bin frameflow -- skills
cargo run --bin frameflow -- plan-with-skill <skill-id> "周末骑行穿过老城" --model-consent
cargo run --bin frameflow -- covers <task-id> --portrait .\3x4.jpg --landscape .\4x3.jpg
cargo run --bin frameflow -- render <task-id> vertical
cargo run --bin frameflow -- publish <task-id> --platform douyin --rights-confirmed
~~~

The analyze and render commands start background jobs. Use `get <task-id>` to check the task stage and result. Set `FRAMEFLOW_URL` or pass `--server` before the subcommand to connect to another Frameflow server.

When a task has a saved shot plan, review it before reanalyzing. Pass the exact `updated_at` from `get` to `frameflow analyze <task-id> --expected-updated-at "<updated_at>"` or set `expected_updated_at` on MCP `analyze_video`. Changed shot boundaries clear the saved plan. On HTTP 409, reload and review the current plan before retrying.

Configure an MCP client to start `cargo run --bin frameflow-mcp` with working directory set to this repository. It communicates over newline-delimited JSON-RPC on standard input and output. Set `FRAMEFLOW_URL` in the MCP server environment if Frameflow is listening at a different address. The server exposes `health`, `list_tasks`, `get_task`, `import_video`, `resolve_douyin`, `analyze_video`, `render_video`, and `prepare_publish_package` tools. Local file paths passed to `import_video` must be accessible to the MCP server process.

Video skills are shared between the UI, CLI and MCP. Use `study --local` or MCP `measure_videos` for offline timing drafts. The source can be `auto` (prefer timeline), `timeline`, `visual` or `markers` (one exported cut). Use `save_video_skill` with the reviewed rules, aspect, level, timing, markers and original references. `list_video_skills` reads the library. Model-assisted `study_videos` and `plan_with_skill` require explicit `model_consent`. Enable `transcribe` or `listen` only when sending audio to the configured models is authorized. Save the reviewed `rules` object with the same ordered `references` array. To use the AI launcher, set `$env:FRAMEFLOW_URL="http://127.0.0.1:8788"` before starting the client.

Both interfaces require explicit rights confirmation before importing or preparing a publishing package. The publish command creates local files for manual upload. It does not publish videos to a platform.

Use `frameflow accounts` to inspect local profiles. The `dispatch` command transfers a reviewed task to creator pages and requires both explicit approval flags. Use `deliveries` to inspect the queue and `cancel-delivery` to remove a waiting upload. MCP exposes `list_publish_accounts`, `dispatch_video`, `list_deliveries`, `cancel_delivery` and `refresh_receipts`. See [distribution modes and request fields](docs/DISTRIBUTION.md) before using them.

The MCP tool `set_covers` takes a task `id` and one or both of `portrait` and `landscape`. Both clients require JPG/PNG files already cropped to the target ratio. The HTTP endpoint `POST /api/tasks/{id}/covers` accepts multipart fields `3x4` and `4x3`, or `remove-3x4=true` and `remove-4x3=true`. Omitted slots remain unchanged. The publish endpoint also accepts `metadata` containing title, description and tags. Use `expected_updated_at` from the task on metadata, cover or package requests to reject stale writes (HTTP 409).

## 配置

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `VIDEO_WORKBENCH_DATA` | `./data` | 本地媒体、任务、分析、渲染和发布包目录 |
| `FRAMEFLOW_PORT` | `8787` | 本机服务端口，修改后同步调整客户端的 FRAMEFLOW_URL |
| `FFMPEG_COMMAND` | `ffmpeg` | FFmpeg 可执行文件名或绝对路径 |
| `FFPROBE_COMMAND` | `ffprobe` | FFprobe 可执行文件名或绝对路径 |
| `UPLOAD_MAX_MIB` | `2048` | 单次上传上限，范围 1–16384 MiB |
| `FRAMEFLOW_PUBLISH_BROWSER` | 自动发现 | 仅在使用平台分发时需要，可指定 Chrome、Edge 或 Chromium 的绝对路径 |
| `PEXELS_API_KEY` | 空 | 可选，仅供本机服务查询 Pexels 视频，不回传给网页 |

## 验证

```powershell
cargo fmt --check
cargo check
cargo test
# 额外测试需要 FFmpeg、FFprobe、libx264 和 Chrome、Edge 或 Chromium，分发使用本机模拟页
cargo test --locked -- --include-ignored
node --check web/app.js
node --check web/covers.js
node --check web/materials.js
node --check web/studio.js
node --check web/distribution.js
node --check src/studio/distribution/form.js
node --check web/skills.js
node --check web/rhythm.js
node --check web/studies.js
node --check web/editor.js
node --check web/editor-live.js
node --check web/editor-voice.js
# 可选离线联调，需要 Python、requests、FFmpeg 和 FFprobe，剪词接口测试还需 jsonschema
cargo build --bins
python tests/analysis_revision.py target/debug/video-workbench.exe
python tests/editor_cleanup.py target/debug/video-workbench.exe
python tests/editor_smoke.py target/debug/video-workbench.exe
python tests/editor_precision.py target/debug/video-workbench.exe
python tests/editor_story.py target/debug/video-workbench.exe
python tests/editor_groups.py target/debug/video-workbench.exe
python tests/editor_motion.py target/debug/video-workbench.exe
python tests/editor_cutaways.py target/debug/video-workbench.exe
python tests/studio_smoke.py target/debug/video-workbench.exe
# 浏览器联调另需 Python Playwright 和 Chromium，可设置 FRAMEFLOW_BROWSER=msedge
python tests/analysis_revision_ui.py target/debug/video-workbench.exe
python tests/studio_ui.py target/debug/video-workbench.exe
python tests/distribution_ui.py target/debug/video-workbench.exe
python tests/editor_ui.py target/debug/video-workbench.exe
python tests/editor_precision_ui.py target/debug/video-workbench.exe
python tests/editor_story_ui.py target/debug/video-workbench.exe
python tests/editor_groups_ui.py target/debug/video-workbench.exe
python tests/editor_motion_ui.py target/debug/video-workbench.exe
python tests/skill_local_ui.py target/debug/video-workbench.exe
python tests/skill_rhythm_ui.py target/debug/video-workbench.exe
python tests/skill_exchange_ui.py target/debug/video-workbench.exe
```
