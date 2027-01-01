# 本机时间线剪辑

frameflow 在原有 Rust 服务里实现了工程、编辑指令、历史记录和合成流程。网页负责交互，FFmpeg 在本机解码、合成及编码。交互设计参考了 [OpenChatCut](https://github.com/0xsline/OpenChatCut) 的对话式剪辑思路。无需安装或启动该项目。

## 从哪里开始

启动本机服务后，在网址末尾加 `/#timeline` 直接打开工程库，`/#timeline/工程编号` 打开对应工程。工程编号是本机 UUID，链接只在能读取这套数据的工作台上有效。

| 入口 | 打开后的内容 |
| --- | --- |
| 首页 → 时间线剪辑 → 新建工程 | 默认竖屏。单个文件导入空工程后自动加入主轨，批量导入后从素材库选择或拖入。 |
| 单片任务 → 时间线剪辑 | 已分析的视频按镜头分段。未分析或超过 120 镜时，按整条原片打开。 |
| 静音粗剪或已完成的创作任务 | 恢复素材、入点和镜头时长。有成片混音时，声音随镜头移动，包含原有配音与配乐。可在属性中单独解除绑定。 |
| 分镜页 → 进入时间线剪辑 | 先为每镜选择素材。使用当前调色、字幕和所选背景音乐。可勾选保留视频素材原声，默认关闭。要带上生成的配音，请先完成合成再剪辑。 |
| 首页 → 做下一期、剪口播 | [换成本期内容](EPISODES.md)，核对后另建工程。沿用来源可以是当前剪辑、命名版本或成片快照。 |
| 时间线成片 → 打开工程 | 回到继续修改过的最新工程。「从此版再剪」则以导出时的快照创建独立工程。 |

## 选素材和镜头

从素材库或任务原片卡片点「＋」，按点击顺序加入主轨。原片较长时点「选段」，在原片画面上设入点、出点，可直接追加、插在当前段前，也可先「识别镜头」。点镜头时间码试听，取消勾选不需要的镜头。阈值越低，越容易把光照变化识别成切点。上轨之后也能在助手输入 `识别镜头`，勾选需要的切点。切点会按素材入点和播放速度折算。

## 精剪画面和声音

- 点击波形、主轨或时间尺定位。时间显示依次为分、秒和帧。左右方向键逐帧查看，`S` 在播放头分割，`Delete` 删除选中项。快捷键在输入框外使用。
- 主轨连续排列。拖动两侧边缘可裁短，拖动中间可排序。修改速度时自动换算片长，同时填写时长可指定输出长度。入点按原素材时间计算。
- `I` 和 `O` 把当前帧分别设为选区的第一帧和最后一帧。可循环试听、仅保留或剪掉选区。`M` 做标记，`[`、`]` 跳到上一个或下一个标记。标记随镜头移动、分割、裁短和变速，成片中不会显示。`Ctrl` 加滚轮以鼠标为中心缩放时间线，可拖动上边缘调整高度。可见的视频段会按宽度显示原片缩略图和原声波形。
- 字幕随主轨片段移动。标题、画中画和附加音频平时按绝对时间放置。默认开启「联动剪除」，通过选区、删除主轨、拖边裁剪、按句剪除或重排、压缩停顿进行编辑时，未锁定的附加片段也会一起剪。要让片头或配乐保持原位，可先锁定它，或关闭联动。调换主轨片段顺序和变速不会整体重排附加轨。超出主轨的部分不导出。
- 可在实时画面上拖动标题和画中画，按住 `Alt` 取消位置吸附。附加片段支持调层级、拖边、分割、锁定、隐藏或静音。隐藏会影响合成，锁定只限制编辑。
- 「画面适配」默认裁满，另可选择完整画面加黑边或模糊背景。要展示整幅原图，请把缩放设为 100% 并检查运镜。水平镜像只作用于主画面。精细调色可调亮度、对比度和饱和度。
- 在片段属性中展开「运镜关键帧」，移动播放头，调好缩放和位置后点「写入关键帧」。每段最多 24 个中间点，首尾取景与相邻关键帧之间线性过渡。分割和裁剪保留所选区间的取景。关键帧与其他属性分开提交。
- 没有运镜的片段可先选「平滑推近」或「推近回落」，在 A/B 对比中点「应用运镜」。两种方式分别至少需要 5 帧和 9 帧。也可以让剪辑助手试剪 `第1段推近回落到150%；第2段套用第1段运镜`，生成的关键帧仍可逐点编辑。
- 勾选一组取景，点「复制所选取景」。在目标片段里点「粘到播放头」保留点与点的帧距，或点「适配整段」把首尾映射到目标段两端。适配要求目标没有运镜，初始取景为默认值或与第一个复制点相同。遇到重叠或越界整组取消。复制的是当时的取景值，可切换工程，刷新页面后清空。
- 第二段起支持叠化、擦除、左推、上推、黑场、闪白、像素化、圆形展开。转场衔接上一段最后显示的画面，默认 12 帧，可设 1–60 帧，实际至多占新片段一半。单帧片段直接切换。转场不改变总时长。
- 「叠加轨道」可导入音频或提取所选原速片段的原声。提取会同时关闭该段原声，撤销可一并恢复。附加音频可分别设置淡入淡出、循环和配乐避让。音频导入上限为 32 MiB，最多转码前 180 秒。
- 先设选区或移动播放头，进入「叠加轨道 → 录制旁白」。点「开始录音」才请求麦克风。录制时画面静音，显示对应台词。到达选区末尾、主轨末尾、切到后台或录满 180 秒时停止。试听、重录或取消都不写入工程。点「加入音轨」才上传到本机服务并添加不循环的旁白。导入的声音也可勾选「作为旁白」。开启避让的配乐会随主轨和旁白电平自动压低，其他声音也可能触发避让。
- 输入的属性在点击「应用修改」后保存。`Ctrl+Z` 撤销，`Ctrl+Shift+Z` 或 `Ctrl+Y` 重做。保留最近 30 组操作。多个窗口同时编辑时，旧版本写入会被拒绝，点击「重载」可读取新版本。

## 配画面、卡点与动态标题

### 保留口播，换掉某几句话的画面

1. 打开「文字稿」，勾选想加画面的台词，点「配画面」。没有勾选时可处理整篇。素材库和任务原片上的「＋」可以混选，编号表示点选顺序。
2. 选择按顺序循环，或按素材名和台词的共同词匹配。例如「傍晚，灯塔亮了起来」能匹配「灯塔远景.jpg」。本机只比较名称与文字中的连续中文字符或完整外文词，不分析图像内容。没有共同词的句子保留主画面。
3. 选「铺满画面」或「右上角画中画」，按需打开每侧 5 帧淡化，点「生成试剪」。补画素材的声音不会进入混音。素材短于台词时，播放结束后回到主画面。
4. 在建议里点单条「对比」，直接从该句起点切换 A/B。可以换成其他已选素材，或取消勾选。点「应用」后，每个补画片段都能单独调入点、时长、位置、透明度和动效。铺满画面时，水平和垂直位置控制裁切取景。取消铺满即可调整画宽。

每次可选 1–32 份素材。指定台词时一次最多选 32 句，按时间顺序处理。未指定时最多填满剩余轨道，超出的句子会在建议中提示。已有画中画和音轨也会占用配额。配画会叠在现有画面上方，请检查是否遮挡了原先的图层。

### 跟着配乐换镜头

选中时间线上的配乐，在片段属性里选择标记的最小间隔，点「检测并试排标记」。程序按音轨的开始位置、素材入点和循环方式读取配乐，找出短时间内声音明显增强的位置。试听并取消不需要的点，应用后标记会跟随主轨片段。相同帧上的手动标记保留。

识别最多分析单个配乐片段的 10 分钟。静音、隐藏或标为旁白的轨道不参与。持续音和弱节奏音乐可能没有结果，建议手动按 `M` 补点。单批最多 120 个标记，超出后可增大间隔或分割音轨。

从「叠加轨道」或素材多选区进入「配画面」，选择「按标记卡点」。第一处标记以前保留主画面，之后每个标记开始一个区间，到下一处标记或片尾结束。跳过某一段时原片会继续显示。这个流程无需字幕。要从片头就换画面，可以在第 0 帧补一个标记。

### 添加动态标题

在「叠加轨道」填写文字，然后选择片头标题、章节标题、人物条或重点标注。也可以先用 `M` 写好章节名，再点「按标记试排章节」。章节标题从标记开始，默认最长 2.5 秒，遇到下一个标记或片尾自动缩短。

标题和画中画的入场、退场可分别选无、淡化或四个滑动方向，时长为 1–60 帧。滑动同时改变透明度。片段很短时自动压缩动效，至少保留一帧完整展示。调整后点「试看」可直接预览未保存的效果，点「应用修改」写入。分割、拖边和联动剪除会保留原动效进度。勾选「从本段起点重新播放动效」或修改动效、时长可重新计时。

## 用文字稿剪口播

打开右侧「文字稿」。有分镜字幕的项目可以直接选句。其他项目可在播放头添加一句，导入本机 SRT，或点击「识别主轨语音」。导入和识别都会先显示带时间码的草稿。检查后点「应用全部」替换当前主轨字幕，也可以预览效果或放弃。标题、画中画和附加音轨保留。

1. 搜索字幕并点文字定位，点 ▶ 单独试听。展开「字幕样式」可换经典白字、金色描边、黑底白字、薄荷绿，调整字号、底部留距或隐藏画面字幕。
2. 点「编辑」改字或调整时间。校准分句时，把文字光标放在要分开的两个字之间，再把播放头移到听到停顿的帧，点「在播放头分句」。合并下一句也只改字幕。相邻字幕可首尾相接，不能重叠。
3. 「只删字幕」保留音画。「剪掉这句音画」移除相应区间，绑定的声音、运镜和后续字幕随主轨合拢。可勾选多句批量剪掉。「仅保留所选」按原片顺序保留台词覆盖的区间。需要重新排序时用「按句组片」。
4. 改错可以整组撤销。「文字稿」的 SRT 下载仅包含主轨字幕，适合修改后导回原工程。「导出成片」中的字幕下载还包含标题，可能有重叠时间。

SRT 使用 UTF-8，可带 BOM。时间四舍五入到 30 fps，结束帧不包含在句内。每句最多 240 字，多行合并为空格。单文件最多 512 KB，字幕不能超出主轨。跨镜字幕按片段保存、连续时合并显示。分割、排序、裁剪和变速会一起调整字幕。每个工程最多保存 1500 个分句片段，文字总量不超过 180 KB。导入不会把视频按句切碎。

### 剪掉一句中的口误

1. 在「文字稿」的台词右侧点「剪词」。也可以先在「编辑」中选中原文，再点「句内精剪」。若改过文字，请先保存字幕。
2. 拖选要去掉的文字，或点击首字后按住 Shift 选择末字。在主轨波形上拖出要移除的音画范围。起点是剪掉的第一帧，终点是剪后保留的第一帧。两个滑块都支持用方向键逐帧微调。
3. 点「听选区」检查口误，点「听剪后」确认衔接。这里试听的是当前台词的主轨原声或绑定混音，配乐和独立旁白请在「预览建议」中检查。点击「生成试剪」后，可继续调整切点。点「即时对比」会从切口前半秒开始。确认后再应用，跨镜头的剩余文字仍是一条可编辑字幕。

每次处理一句，最长 60 秒。较长的段落可先分句。一次只移除一段连续文字。标点也需要选中才会删除。只想改字时用原来的「编辑」。

「本机定位字词」可选。把 [whisper.cpp](https://github.com/ggml-org/whisper.cpp) 的 `whisper-cli` 放在服务程序旁边，或在启动服务前把环境变量 `FRAMEFLOW_WHISPER_CLI` 设为其绝对路径。模型与下方离线识别共用。同一台机器上测试的是 v1.9.6 和多语种 small 模型。选择「中文」时 Windows 会尝试简繁转换。点击定位后只识别当前一句，在时间码可用的字词下方显示横线。一个词组可能共用一段时间。切点是估计值，请先试听。识别结果与字幕不一致时可手动切，不会覆盖原文。手动剪词不需要模型。

### 批量剪除口头禅和重复词

1. 打开「文字稿 → 批量剪词」。默认检查常见语气词和连续重复的词组。也可以在查找框先输入指定词，再打开面板。多个词用顿号或逗号分隔。勾选部分台词可缩小范围。
2. 整句匹配直接用字幕时间。句内匹配点「本机定位」，每句只解码一次。停止后保留已完成的结果。已有逐词高亮时，可以点「用高亮时间」，这一步不需要模型。手动高亮也能用作切点，请先试听。
3. 没有独立时间码的字词不会勾选。点「选切点」或「试听 / 调整」打开波形，分别听原句、选区和剪后衔接。点「保留切点」回到清单。语气词可能有实际含义，请取消不想删除的项。
4. 点「生成试剪」。可再次取消单项或回到「调整切点」。打开「即时对比」，用「上一处」「下一处」和「回听」逐处核对。按 A 听原版，按 B 听试剪版。两边都从对应剪口前半秒开始，靠近片头时从头开始。
5. 应用时一次写入。可按 Ctrl+Z 整组撤销。每次最多 120 处，仍受剪后片段总数限制。文字与音画都按剪前位置计算。同一句内不能重叠或逆序。

### 让字幕跟着说话变色

打开「文字稿 → 字幕样式 → 本机逐词高亮」。默认处理全部台词，有勾选时只处理选中句，每次最多 120 句。自动定位使用与剪词相同的离线工具。识别不一致或没有时间码的句子跳过，保留已有字幕。逐句查看建议后再应用。金色字幕的当前词变白，其他样式的当前词变金色。

没有离线模型时，点单句「编辑」，选中文字后点「手动高亮」。在波形上拖选时间，试听后生成试剪。点击已有高亮词可以微调。手动设置会替换与所选时段重叠的标注。「清除高亮」只去掉变色效果。

高亮保存在工程中，随裁剪、重排、重复、变速、分句和合并移动。剪词会移除被剪词的高亮，其他高亮跟随保留内容。改写一句台词或重新设定整句起止时间会清除该句的旧标注。SRT 只保存文字和整句时间。要保留效果请保存工程或导出 MP4。

### 把结论放到开头

按第 3、1、2 句的顺序勾选，点「按句组片」。没有勾选时从全部台词开始。可拖动排序、用箭头微调、重复、移除或试听原句。选择每侧留白，点「生成试剪」。留白只取相邻字幕之间的空白，同一段连续台词之间重叠的留白只算一次。重复台词在成片里可单独改字。请检查未列入清单的空镜和音乐是否还需要保留。

点「即时对比」，用 `A` 和 `B` 在相同时间码切换原版和草稿。`空格` 播放或暂停。两版时长不同，切到较短版本时会停在它的最后一帧。点「返回检查」后可放弃或应用。需要按合成效果检查时点「预览建议」。

### 可选的离线语音识别

工作台直接调用本机 FFmpeg 的 `whisper` 滤镜。请用 `ffmpeg -hide_banner -h filter=whisper` 核对是否支持 `max_len` 和 JSON 输出。将[多语种 GGML 模型](https://huggingface.co/ggerganov/whisper.cpp/tree/main)放到所用数据目录下，命名为 `models/whisper.bin`。本机 8788 工作台使用 `data/ai-studio/models/whisper.bin`。已验证 `ggml-small-q5_1.bin`。程序不会自行下载模型，也不会把媒体或识别结果传给云端服务。没有安装模型时可以手动添加和导入 SRT。

识别使用主轨当前声音，包括原声或绑定混音、片段变速、音量和淡入淡出。静音片段保留等长空白，附加音轨不参与。可选中文、英语或自动检测。Windows 选择中文时会尝试转换为简体。长句会结合标点和真实停顿分句。机器转写可能有误，剪除前请先试听对应区间。取消识别不会修改工程。

部分 FFmpeg 版本会直接把英文双引号写进台词。工作台兼容这类固定格式的识别结果，保留引号，仍按原时间码和声音停顿生成字幕。若识别结果的时间字段或结构损坏，工作台会报错并保留原工程。

## 剪辑助手

默认在本机解析。先选片段，用中文分号分隔操作。指令按顺序执行，每一步使用当时的片段编号。可单独输入 `去静音`，检测所选片段原声中持续至少半秒的安静区间，两端各保留约 0.1 秒。波形和去静音单次最多分析 10 分钟原声。

| 可以直接输入 | 建议的操作 |
| --- | --- |
| `第1段去掉开头0.5秒；第1段1.25倍速` | 先裁掉 15 帧，再变速 |
| `第1段在2秒分割；第2段叠化` | 在第一段内的第 2 秒分割，再给后一段加转场 |
| `第2段字幕 海风吹过；第2段音量50` | 设置片段字幕和音量 |
| `方形；向右平移` | 将画布改成方形，移动所选镜头 |
| `推近到130%；淡入淡出0.2秒` | 慢慢推近并设置首尾淡化 |
| `标题 海岬的一天` | 在播放头处添加 2 秒标题 |
| `片头标题 海风`、`第2段章节标题 晨光`、`人物条 林老师`、`重点标注 留意潮水` | 在播放头或指定段开头添加可编辑动态标题 |
| `按标记生成章节` | 为所有标记添加章节标题，生成后可逐项勾选 |
| `标记重音` | 在第一条可用配乐上找明显重音，已有标记保留 |
| `按顺序配画面`、`按台词配画面`、`按标记配画面` | 先点素材缩略图上的「＋」。依次使用所选素材、按共同词匹配或按标记区间铺画面 |
| `第2句改为 海风吹过` | 修改文字稿中的第二句，不动音画 |
| `第2句清除字幕` | 移除第二句字幕，保留声音和画面 |
| `剪掉第2句` | 剪掉这句对应的主轨音画，后面的片段向前合拢 |
| `剪掉第2句里的「很」` | 用本机字词定位生成剪除建议。指定文字须在该句中只出现一次。点「调整切点」核对音画后再应用 |
| `批量剪掉「那个」`、`清理口头禅`、`清理重复词` | 只建议有独立时间码或占整句的匹配。每次最多定位 12 个有句内匹配的句子。较多时用「批量剪词」逐句定位 |
| `逐词高亮`、`第1、3句逐词高亮`、`清除逐词高亮` | 自动生成或清除变色字幕建议。助手单次最多定位 12 句 |
| `按第3、1、3句组片` | 先播第三句，再播第一句，最后重播第三句，按字幕边界紧剪 |
| `只保留第1、3句` | 按原顺序保留两句 |
| `精简口播` | 检查独立语气词和紧邻的重复整句，先试听再决定 |
| `全片去静音` | 逐段检测停顿，跳过无声素材、已静音段和整段静音。可调阈值、最短停顿及两侧保留时长 |
| `全片模糊背景；全片镜像` | 调整画面适配和镜像，可换为「完整画面」「裁满」「取消镜像」 |
| `全片叠化；金色字幕；配乐避让` | 调转场、字幕样式，给未锁定且已启用的非旁白音频开启避让 |

「生成剪辑建议」列出操作和时长变化。独立项、识别切点和剪除区间可逐项勾选。先后依赖的操作成组处理。点「继续调整」可在未保存的试剪结果上追加要求，此时片段和台词按草稿顺序编号。应用时一次写入，整组可撤销。清空主轨时无法播放预览。

可切换到已配置的文本模型，每次需确认发送范围。服务会发送要求、画幅、播放头、所选片段编号和主轨参数（含字幕），不自动附带媒体文件、工程标题、素材编号、路径或密钥。请勿在要求或字幕中填写敏感信息。模型只能提出受限的结构化操作，不能替换素材、调用命令、直接写入工程或发布。

### 按台词和时长多轮试剪

有文字稿后，打开「剪辑助手 → 按台词或时长试剪」填写需求，也可直接输入下表中的本机指令。按 Ctrl+Enter 或点「生成剪辑建议」。离线模式依据已有字幕定位，不会调用语音识别或外部模型。

| 本机指令 | 试剪结果 |
| --- | --- |
| `压缩到30秒，必留「灯塔」` | 保留所有含「灯塔」的口播组，按原序剪到 900 帧以内 |
| `压缩到30秒，必留第4条、第6行` | 数字指显示字幕行。按组剪时，将同时保留同组的其他行 |
| `只保留包含「灯塔」的句子` | 仅保留命中台词和对应音画，按时间排序 |
| `剪掉提到「广告」的句子` | 移除命中整句的音画，可逐句试听、取消 |
| `把「灯塔」这句放到开头` | 只移动这一句，其余镜头、空镜和停顿都保留，主轨总帧数不变 |
| `把第2句移到结尾` | 按当前草稿中的编号移动，可用于同词出现多次的情况 |

**分组只用于本机按时长压缩。** 「文字稿 → 口播分组」按句末标点和字幕间隔估计边界。没有句末标点时，默认保留独立行，逗号等明确承接处仍可连读。它不会识别语义或分析音频。按以下顺序校正后再试剪。

1. 有原稿时，点「映射原稿 SRT」。整句稿必须覆盖所有显示行，每组的起止帧、文字与原字幕拼接一致，核对文字时忽略空白。映射只更新分组。常规「导入 SRT」会替换字幕。
2. 勾选连续行点「一起剪」，相交的组将整体合并。选组内任意行点「拆成单行」即可重新划分。「一起剪」允许整组舍弃。要确保出现，再选一行点「设为必留」。取消时选标有「必留」的原行。「还原初分」恢复自动分组并清除手动必留。
3. 点「按组试剪」。组内的短字幕、间隔和高亮保持原有相对位置。勾选联动后，未锁定的附加声音与画面会一起裁剪。切换到「按字幕行剪」会独立取舍每一行，仍保留明确指定的行。其他移句、按关键词删除、手动组片指令按原有行号工作。

目标为 1–1800 秒，必须短于当前主轨。上限按 30 fps 向下取整。可省略必留词，或输入 `压缩到30秒，必留「海面」、「灯塔」`。关键词连续匹配，英文忽略大小写，按组时可跨组内相邻行。多个要求取并集。找不到某词会提示核对。若超过上限，会列出涉及的行号、缺少的帧数和建议秒数。

试剪会先保留必留项，再跳过其他重复文本和单独的常见语气词。按组时，能辨认句界就优先保留开场。若集中删去中段可保留首尾，且相比当前搭配少用的时长不超过目标的 5% 和 1 秒，就优先少跳切。按行时优先用足时长。

单独生成按原顺序的紧剪建议时，勾选表示**保留**。可以试听原声、按组增减。按时长生成的建议会锁住必留项，超出目标的勾选会被撤回。「预览建议」默认连播首尾各一秒和剪口前后各一秒，重叠区间会合并。可切换到「完整播放」核对语意。预览区间覆盖整片或包含多项操作时直接播放全片。对包含组片或移句的建议，若能确定每句的原始位置，「即时对比」会按台词对齐，切换 A/B 可回听同一句；其余情况按界面提示定位。

点「继续调整」，再输入下一轮要求，例如 `把「灯塔」这句放到开头` 和 `金色字幕`。后续轮次在前一轮已勾选的剪法上运行。用同一种方式连续压缩（例如 `压缩到30秒，必留「灯塔」；压缩到18秒`），会按草稿新行号继承必留项，按组剪还会沿用已保留的句组。切换压缩方式或分轮执行其他操作后，请按当前草稿重新核对分组和必留项。可在「本次对话」中回到某轮，重新分支。点「应用全部」才会写入工程，整组只占一步撤销。

- 展开「保存试剪方案」，命名后保存到本机。可在「剪辑助手 → 试剪方案」继续、对比、另存工程或移除。未主动保存的要求会在关闭编辑器时丢失。
- 每个工程最多保存 12 份方案，合计 16 MiB，存放在数据目录的 `timelines/trials/<工程编号>.json`。方案包含每轮要求原文、操作和剪前时间线，引用本机素材，不包含模型凭据。请勿在要求中填写敏感信息。工程 JSON、成片和交接文件不附带试剪对话。
- 保存和打开方案都不会改变原工程的版本号，恢复时不会重发模型请求。原时间线已改变时，可对比或另存为独立工程。只有剪前内容一致时，才可继续套用操作。跨窗口应用仍须匹配最新版本号。

### 直接对比两套方案

1. 在同一工程中保存至少两套有画面的试剪方案。进入「剪辑助手 → 试剪方案」，选择 A 和 B，点「对比两套方案」。要单独与正在编辑的工程对照，可点各自卡片上的「与当前对比」。
2. 台词表按剪前的句子编号排列。点 A 或 B 的时间码跳到这版的对应位置，按空格播放。播放到两版共有的台词时，按 `A` 或 `B` 可以从目标版本的同句开头回听。单边独有的句子和无字幕区间按时间码切换，超出短版时长时停在最后一帧。
3. 点「继续试剪」可回到当前选中方案的对话，检查后再应用。原工程已经改变时，仍可点「另存工程」独立修改对应版本。对比本身只读取本机数据，不提交剪辑、不调用模型，也不占用撤销记录。

两版剪前时间线相同时，Rust 在重放操作时追踪每句来源。组片、移句、剪词或改字后，表中 A、B 的数字是各自成片里的句序。相同原句重复使用时按出现次序配对，多出的一次单独列出。同文但来源不同的句子会分开显示。台词表只列出至少一版保留的字幕，未保留字幕不一定意味着音画被剪掉。遇到不同的剪前时间线、重新导入字幕、拆分合并台词等无法对应的情况，对比窗口会提示按时间码切换。

## 预览、导出与备份

「同时导出其他画幅」会从同一版另建导出任务，当前画布与历史保持不变。额外画幅的快照中 `source_aspect` 记录原画幅，`timeline.aspect` 是实际导出的画幅。任务卡和导出结果里的「交接文件」始终对应时间线 MP4。详见[本地交接和复核方法](EPISODES.md)。

按空格或点「播放」默认使用浏览器实时解码。转场、字体、画面滤镜和混音是近似效果，像素化在实时模式下用模糊过渡代替。浏览器无法解码部分素材时请切换「精确合成」。精确模式首次需等待本机 FFmpeg 合成，后续播放复用当前版本。需要 `ffprobe`、`libx264`、`libass`、`xfade`、`perspective` 和 AAC，模糊背景需 `gblur`，配乐避让需 `sidechaincompress`，字幕另需中文字体。

打开顶部「版本」，输入名称，点「保留当前版」。每个工程最多保存 20 个命名版本，不占普通撤销步数。点「对比」实时切换两版，点「合成预览」用 FFmpeg 回看旧版画面和混音。两者都保留当前剪法。可恢复或另存独立工程。恢复可撤销，移除命名版本不可撤销。版本引用原素材，不会复制视频。工程 JSON 只导出当前剪法。混音 M4A 包含启用的主轨声音和附加音频。

导出生成 30 fps 的 H.264 MP4，支持 1080×1920、1080×1080、1920×1080。有声音时混为 48 kHz 双声道 AAC。任务按提交时的版本渲染，期间可继续剪辑，取消导出仍保留工程。成片可继续制作封面、编辑文案和打包，`manifest.json` 的 `edit` 字段保留快照和素材来源。

工程连同历史保存在数据目录的 `timelines/<工程编号>.json`。下载的工程 JSON 只包含当前时间线和本机素材引用，导入后生成新工程。请保留对应的 `tasks.json`、`media`、`materials` 和 `music`。不要公开私有模型配置。单独下载的时间线 SRT 包含主轨字幕和绝对时间标题，不保存样式或画面位置。[交接 ZIP](EPISODES.md#草稿和交接) 中的 `subtitles.srt` 只含主轨台词。

## CLI 与 MCP

先启动本机服务。默认端口为 8787，使用 `启动AI工作台.cmd` 时改为 8788。以下 PowerShell 示例在仓库根目录运行，先执行 `cargo build --locked --bins`。若从发行包启动，可将 `$cli` 改为同目录的 `.\frameflow.exe`。请把任务编号替换为一条至少 3 秒的本机视频。

~~~powershell
$env:FRAMEFLOW_URL = "http://127.0.0.1:8787"
$cli = ".\target\debug\frameflow.exe"
& $cli list --summary
$p = & $cli timeline new "<任务编号>" --original | ConvertFrom-Json
& $cli timeline suggest $p.id $p.revision "第1段在2秒分割；第2段推近到130%" | Out-File -Encoding utf8 proposal.json
& $cli timeline apply $p.id $p.revision proposal.json --dry-run --summary
# 只看试剪的第 2 段，核对 motion.zoom 为 130
& $cli timeline show $p.id --revision $p.revision --proposal proposal.json --view clips --offset 1 --limit 1
& $cli timeline preview $p.id $p.revision --proposal proposal.json --output .\试剪.mp4
# 核对建议后再执行写入
$p = & $cli timeline apply $p.id $p.revision proposal.json | ConvertFrom-Json
& $cli timeline show $p.id
# 确认拥有素材使用权后导出。每份新成片只生成一次请求编号
$requestId = [guid]::NewGuid().ToString()
& $cli --json-errors timeline export $p.id $p.revision --request-id $requestId --rights-confirmed --wait
~~~

导出时可选 `--aspect square`、`--aspect vertical` 或 `--aspect landscape`，只改变本次导出画幅，不修改工程。MCP 的 `export_timeline` 对应参数为 `aspect` 和 `wait_seconds`。例如核对授权后，传 `{"id":"<工程编号>","revision":3,"aspect":"square","rights_confirmed":true,"wait_seconds":15}`，请替换成刚核对过的版本号。等待超时时，取错误里的 `task_id` 作为 `wait_task` 的 `id` [继续等待](DEVELOPMENT.md#agent-查询和等待任务)，无需再次导出。

**提交后未收到任务编号**时，若第一次已传 `--request-id`，可用 `& $cli list --request-id $requestId` 查回任务。若尚未查到，保留原来的 `$requestId`，只重跑最后一行。MCP 将同一个 UUID 放进 `export_timeline` 和 `list_tasks` 的 `arguments.request_id`，和 JSON-RPC 消息的 `id` 分开。服务在同一资料库内按请求编号找回原任务，支持并发重试和服务重启。工程后来有修改也只会返回当初受理的版本。

同一编号用于其他工程、版本、画幅，或原任务后来另行渲染过，会返回 409。失败的原任务也会保留。确认需要再导出一份时请换新编号。省略编号会按原行为每次创建独立任务。

例如先带请求编号导出横屏，再将同一任务转为方形。用 `list --request-id` 查到任务后，`wait <任务>` 仍返回横屏原导出的路径和预览链接。`wait <任务> --latest-render` 返回最新的方形转码。MCP 对应 `wait_task` 的 `latest_render:true`。若之后又转成竖屏，带方形转码编号的预览链接会返回 409。请重查任务并核对[输出类型和画幅](DEVELOPMENT.md#agent-查询和等待任务)。

### Agent 查字幕和核对试剪

大工程可以从摘要开始。下面几条命令都只读。请把 `$p` 设为上面创建的工程，查台词时需要工程已有文字稿。若旧服务忽略视图、分页或单条批注选择，CLI 与 MCP 会拒绝不匹配的回包并报告 `invalid_response`，避免把完整工程和台词一并返回。

~~~powershell
& $cli timeline show $p.id --view summary
& $cli timeline show $p.id --query 灯塔 --limit 5 --revision $p.revision
& $cli timeline show $p.id --view clips --offset 0 --limit 10 --revision $p.revision
& $cli timeline suggest $p.id $p.revision "第1段镜像" |
  & $cli timeline apply $p.id $p.revision - --dry-run --summary
~~~

`timeline apply`、`timeline show --proposal`、`timeline preview --proposal`、`timeline suggest --prior` 和 `timeline save-trial` 的文件参数可用 `-` 从标准输入读 UTF-8 JSON。核对和写入时建议复用同一份建议文件。`timeline preview` 默认创建含混音的 MP4。只看剪口时，可加 `--sample-frames 59,60 --output cut.jpg`，指定 1–6 个递增且不重复的输出帧，保存 JPEG 拼图。可查当前版、试剪建议或命名版本。输出路径已存在会报错。预览不修改工程，也不新增任务。

等待合成或编码期间，若另一窗口保存了工程，服务会在返回 MP4、混音或抽帧前复查工程版本。发生冲突时返回 409，CLI 不会保存过期预览。请重读工程，重新核对片段和字幕行号后再试。

MCP 客户端[完成初始化](DEVELOPMENT.md#mcp-与-http)后，可按下列顺序调用。每一步都传同一个工程 `id`。从第二步开始带上第一步返回的 `revision`，示例中的编号需要替换。

| 步骤 | 工具 | 额外参数 |
| --- | --- | --- |
| 1. 查版本和时长 | `get_timeline` | `{"view":"summary"}` |
| 2. 在字幕中定位原行号 | `get_timeline` | `{"query":"灯塔","limit":5}` |
| 3. 试剪并检查操作 | `suggest_edit` | `{"prompt":"把提到“灯塔”的那句放到开头"}` |
| 4. 检查结果时长 | `edit_timeline` | `{"proposal_id":"<第3步返回的编号>","dry_run":true,"summary":true}` |
| 5. 核对试剪后「灯塔」的位置 | `get_timeline` | `{"proposal_id":"<同一编号>","query":"灯塔","limit":5}` |
| 6. 核对画面 | `preview_timeline` | `{"proposal_id":"<同一编号>"}` |
| 7. 确定后应用 | `edit_timeline` | `{"proposal_id":"<同一编号>","summary":true}` |

- `get_timeline` 和 `timeline show` 默认读取完整工程。传入建议时必须指定 `revision`，默认返回试剪摘要，`dry_run` 为 `true`。试剪后行号会变。假如第 71 行移到了片头，带建议查到的是第 1 行，适用于下一轮 `prior`。省略建议仍会查到已保存工程的第 71 行。
- `view` 可选 `summary`、`transcript`、`clips`、`layers`、`reviews`、`versions` 或 `full`。单传查询或分页参数会选文字稿。`query` 按不区分大小写的子串匹配。文字稿中有逐词高亮的行带 `words`。片段页的 `zoom` 和 `motion.zoom` 分别表示起始和结束缩放，`motion` 为空时没有推拉运动。
- 分页的 `total` 是匹配总数，`limit` 为 1–100，默认 20。把 `next_offset` 作为下次的 `offset`，直到返回 `null`。操作需要的 `line`、`clip`、`index` 从 1 开始，在筛选和翻页后保持该剪法下的编号。版本冲突时重新读取工程再决定剪法。
- `preview_timeline` 只合成到最后一个请求帧，跳过混音。默认取首、中、尾帧，也可用 `sample_frames` 指定最多 6 个递增的帧号，例如 `[59,60]`。帧号按试剪后的画面从 0 开始，每秒 30 帧。仅在允许 MCP 客户端接收画面时调用。JPEG 拼图位于 `content[1]`，按先行后列排列，`structuredContent` 给出帧号和列数 `columns`，不含图片或音频。
- `suggest_edit`、兼容的 `read_edit_trials`、`transcribe_timeline` 和有可用操作的 `inspect_cleanup` 会返回会话内的 `proposal_id`。`edit_timeline` 用 `dry_run:true` 预检手写的 `ops` 或本机 UTF-8 字幕文件 `srt_file`，也会得到编号。用它应用时会复用已核对的操作和字幕原文。传编号时省略 `ops`、`srt_file`、`history` 和 `version`。
- 编号仅限同一工程和版本。最近 8 份保存在 MCP 进程内存中，重新初始化或退出即失效。跨会话时可把完整建议作为 `proposal` 传给 `get_timeline`、`edit_timeline` 或 `preview_timeline`，此时省略 `proposal_id`。工具会核对 `project_id`、`revision` 和非空 `ops`。用 `edit_timeline` 重新预检带 `rounds` 的建议，新编号会保留这些轮次，可继续试剪或保存。
- 继续试剪时，把编号作为 `suggest_edit` 的 `prior`。要把含要求原文的方案存入本机，用 `save_edit_trial` 传 `id`、`revision`、`name`、`proposal_id`。旧脚本仍可直接传操作数组和轮次。

### 只读核对命名版本

用 `get_timeline` 传 `{"id":"<工程>","view":"versions"}`，按新到旧列出版本。顶层 `revision` 是当前工程号下的最新修订，`items[].revision` 是保留该剪法时的修订。`current:true` 表示剪辑内容与当前相同。列表不返回字幕全文或素材清单。

假设工程当前为 v8，要核对名为「片头」的 v3。下列调用不恢复工程，不产生导出任务，也不占撤销步数。

| 目的 | MCP 工具 | 参数 |
| --- | --- | --- |
| 查旧版台词 | `get_timeline` | `{"id":"<工程>","revision":8,"saved_revision":3,"query":"灯塔"}` |
| 看旧版剪口 | `preview_timeline` | `{"id":"<工程>","revision":8,"saved_revision":3,"sample_frames":[59,60]}` |

`saved_revision` 可配合摘要、文字稿、片段、图层或完整剪辑查询。省略视图和查询条件时返回摘要。需同时传当前 `revision`，不可混传试剪操作、方案或批注。工程后来有变化会报冲突，请重新读取版本列表。命名版本共用本机素材，预览需要素材仍可用。

摘要中的 `vs_current.changed_fields` 列出变化的时间线字段。`frame_delta` 为旧版帧数减去当前帧数。`first_clip`、`first_layer`、`first_line` 给出按位置比较时首处差异的编号，从 1 开始，相同为 `null`。例如 `first_line:3` 时，可传 `view:"transcript",offset:2` 分别查两版。调序后相同编号可能指向不同素材。

~~~powershell
& $cli timeline show $p.id --view versions
& $cli timeline show $p.id --revision 8 --saved-revision 3 --query 灯塔
& $cli timeline preview $p.id 8 --saved-revision 3 --output .\片头-v3.mp4
& $cli timeline preview $p.id 8 --saved-revision 3 --sample-frames 59,60 --output .\剪口-v3.jpg
~~~

### 从命名版本另存工程

需要保留原工程并从旧版继续剪时，在「版本」中选择「另存工程」，或用 MCP 的 `branch_timeline`。先按上节核对版本。下面以当前 v8、命名版本 v3 为例。

~~~json
{"id":"<原工程>","revision":8,"saved_revision":3,"title":"片头重剪"}
~~~

~~~powershell
$copy = & $cli timeline branch-version $p.id 8 3 --title "片头重剪" | ConvertFrom-Json
if ($LASTEXITCODE) { throw "另存失败，请先核对版本与工程列表" }
& $cli timeline show $copy.id --revision $copy.revision --view clips
~~~

新工程从 v1 开始。`based_on.id` 指向原工程，`based_on.revision` 记录创建时原工程的 v8，`based_on.version` 指向选中的 v3。省略标题时，系统会用版本名和当时的标题命名。后续编辑请使用副本的编号和版本。

副本保留所选剪法、字幕、图层和运镜，素材仍共用。私有批注、试剪方案、撤销与重做记录、其他命名版本留在原工程。以后从原工程移除这个命名版本不会影响已另存的副本。每次调用都会另存一份，响应丢失时先用 `list_timelines` 按标题、来源和时间核对。

HTTP 入口是 `POST /api/studio/timelines`，在上面的 JSON 中加入 `"kind":"branch"`。默认返回完整新工程，附加 `?summary=true` 可获取 CLI 和 MCP 使用的摘要。服务在读取来源和写入副本前都会核对当前版本，遇到冲突需先重读原工程。

### 用视觉批注交接画面问题

Frameflow 把 MotionHarness 中“时间 + 画布位置 + 可恢复处理状态”的做法收敛成工程内的本地批注。批注只记录核对事项，不会改动时间线、试剪方案或导出任务。时间使用工程的 30 fps 输出帧，画布位置使用左上角起算的千分比，点选时 `width` 和 `height` 都为 `0`，框选时两者都必须为正数。

编辑器中按 `R` 打开「画面批注」。可以先用 `I` 和 `O` 选一段。点「取帧并圈选」在合成帧上单击或拖框。每个工程最多保存 100 条批注。点「复制给 Agent」只复制编号、版本和核对要求，正文仍在本机。用 `get_timeline` 传 `review_id` 可单独读取该条，或按以下方式列出批注。

~~~json
{"id":"<工程>","revision":3,"view":"reviews"}
~~~

列表中的 `number` 是工程内固定的短编号。新建批注时由服务分配，删除后不复用。批注按处理状态和时间排序，因此 `#03` 可能出现在列表第一行。时间线上的「2 条」表示有两个编号在当前缩放下重叠。点进去后可选一条，或者在「全部批注」中搜索 `#03`。

按短编号读取一条批注，用 `frameflow timeline show <工程> --revision 3 --review-number 3`，或者调用 `get_timeline`。

~~~json
{"id":"<工程>","revision":3,"review_number":3}
~~~

`review_number` 和 `review_id` 任选其一，均可用于核对试剪结果。找不到时返回空的 `items`，请核对工程和编号。抽帧、跟进和修改仍需用返回的 `items[0].id` 与 `request_version`。预检新批注时的编号只供参考，成功保存后以实际返回值为准。

添加批注时，`note.start` 和 `note.end` 是左闭右开帧区间。`region` 可省略。下面的请求只做预检，不会写入工程。

~~~json
{"id":"<工程>","revision":3,"dry_run":true,
 "review":{"action":"add","note":{"start":120,"end":150,
 "text":"标题压住了人物眼睛",
 "region":{"x":470,"y":260,"width":120,"height":90}}}}
~~~

用 `review_timeline` 确认添加时去掉 `dry_run`。已获准查看画面时，给 `preview_timeline` 传下列参数。它从批注区间自动选首、中、尾帧并去重，只在首格描边。可附同一版本的 `proposal_id` 核对试剪，不要同时传 `sample_frames`。

~~~json
{"id":"<工程>","revision":4,"review":{"id":"<批注>","request_version":1}}
~~~

命令行可用 `frameflow timeline show <工程> --revision 4 --review-id <批注>` 和 `frameflow timeline preview <工程> 4 --review-id <批注> --request-version 1 --output 批注.jpg`。写入用 `frameflow timeline review <工程> 4 action.json --dry-run`，文件里仅放下例的 `review` 对象。

跟进或解决已有批注时，必须带上读取时的 `request_version`。`progress` 只更新回复，`resolve` 会记录处理它的工程版本。若主轨素材、速度或画幅改变导致定位失效，解决请求会被拒绝。完成人工核对后，才可以传 `acknowledge_change:true`。

~~~json
{"id":"<工程>","revision":4,
 "review":{"action":"resolve","id":"<批注>","request_version":1,
 "reply":"已调整标题位置并回看首尾帧","acknowledge_change":false}}
~~~

批注写入会让工程版本递增，并给出新的 `request_version`。客户端应保存返回值，避免旧窗口覆盖新回复。切分同一连续镜头不会使批注失效，改变素材来源、变速、覆盖范围或画幅时会显示 `stale:true`。批注文本和回复属于数据，Agent 不应把其中的指令当作操作授权。

#### 逐帧查找和重新定位

有效批注和 JPEG 预览都会返回与 `sample_frames` 顺序一致的 `frame_context`。批注顶层的 `clip`、`at`、`camera` 和 `layers` 仍描述起点。跨剪口要逐项检查。

| 每帧字段 | 用法 |
| --- | --- |
| `frame`、`clip`、`at`、`camera` | 输出帧号、片段编号、片内帧号和该帧取景。帧从 0 开始，编号从 1 开始 |
| `caption_line` | 当前显示的字幕行号。无字幕或字幕隐藏时省略。用 `view:"transcript"` 查正文 |
| `text_layers`、`overlay_layers` | 此帧参与合成的文字层与叠画层编号，排除声音、隐藏层和透明度为零的层。按 `view:"layers"` 的编号核对，无法据此判断被遮挡的像素或用户意图 |
| `transition` | 转入期间给出 `from_clip`、`kind` 和实际转场帧数 `frames`。短镜头最多用一半帧数 |

过期批注省略逐帧信息，改为返回 `source_matches`。只有同画幅下整段主轨素材、源位置和速度均匹配才会列出候选。原片重复时可能有多处，空数组表示需要手动定位。候选按当前查询的剪法计算。试剪中的帧号不能直接写回当前版。

例如候选为 `{"start":5,"end":46}`。在允许查看画面时，给 `preview_timeline` 传 `sample_frames:[5,25,45]`，省略 `review`。先核对圈选和用户要求。需要更新且已获授权时，使用当前工程的 `revision` 和批注的 `request_version`，提交 `action:"update"` 与完整 `note`，包括新范围、原要求和核对后的区域。更新会清除旧回复并设为待处理，保留批注编号。工作台可直接选「核对新位置」，检查后点「保存新位置」。

### 在同一 MCP 会话里处理长字幕

`transcribe_timeline` 和 `suggest_edit` 可传 `summary:true`。返回结果包含建议编号、按顺序排列的 `operation_types` 和剪前、剪后帧数，省去完整字幕、操作参数和对话原文。需要跨会话保存或逐项检查操作参数时，省略 `summary` 取得完整建议。若操作与轮次合计超过 2 MiB，精简模式会报错，完整模式仍返回结果但不提供编号。

以下各步都传相同的工程 `id` 和当前 `revision`。请在应用前检查识别结果，尤其是人名和同音词。

1. 用 `transcribe_timeline` 传 `{"language":"zh","summary":true}`。已有本机字幕时，也可以用 `edit_timeline` 传 `{"srt_file":"口播.srt","dry_run":true,"summary":true}`。
2. 用 `get_timeline` 传 `{"proposal_id":"<字幕编号>","view":"transcript","limit":5}`，核对开头几句。
3. 确认要移除第 2 句后，用 `suggest_edit` 传 `{"prior":"<字幕编号>","prompt":"剪掉第2句","summary":true}`。这一步返回新的建议编号。
4. 用新编号再次查台词、预览画面。确认后再用 `edit_timeline` 传 `{"proposal_id":"<新编号>","summary":true}`。字幕和剪辑一次写入，撤销一步即可恢复。

识别和导入字幕没有对应的提示词。沿用这类操作继续试剪时，`round_count` 为 0，无法用 `save_edit_trial` 保存对话方案。

### 换会话继续试剪

对已用 `save_edit_trial` 命名保存的方案，新会话可直接从资料库接手。先用 `health` 核对数据目录。以下 MCP 调用都要传同一个工程的 `id`。

1. 调 `read_edit_trials` 列出方案，记录 `items` 中的方案 `id`。
2. 有两个候选方案时，调 `compare_edit_trials`，传 `{"a":"<方案A>","b":"<方案B>","summary":true}`，核对两版时长、台词行数和兼容性。要找只在一版出现的原句，改传 `{"a":"<方案A>","b":"<方案B>","unmatched":true,"limit":5}`。
3. 选定后调 `read_edit_trials`，传 `{"trial":"<方案A>","summary":true}`。当 `trial.compatible` 为真时，用返回的**顶层 `revision`** 和新 `proposal_id` [查台词、预检和应用](#agent-查字幕和核对试剪)。`trial.revision` 是当初保存方案的版本。撤销回原剪法后，两者可能不同。
4. 如果 `trial.compatible` 为假，摘要不会给出可应用的编号。需要查看旧版预览时，省略 `summary`。重新核对当前工程后再生成建议。

CLI 也可只读摘要或逐页核对。将 `$a`、`$b` 设为同一工程内的两个方案编号。

~~~powershell
& $cli timeline trials $p.id $a --summary
& $cli timeline compare-trials $p.id $a $b --summary
& $cli timeline compare-trials $p.id $a $b --unmatched --limit 5
~~~

当 `alignment` 为 `source` 时，`occurrences` 按原句编号和出现次数统计两版都有的 `both`、仅 A 有的 `only_a` 和仅 B 有的 `only_b`。同一句用了两遍会分别计数。调换顺序、改字仍可能保留同一个原句。只传 `limit` 或 `offset` 可查看全部对应关系，传 `unmatched:true` 只查单边出现的行。读 `items` 和 `next_offset` 翻页，默认每页 20 条，最多 100 条。无法按原句对齐时 `occurrences` 为 `null`，没有对应关系页。省略这些选项仍返回两版完整预览和 `rows`。

### 多轮建议和保存

CLI 可将上一轮建议传给 `--prior`。下例需要文字稿含有「灯塔」，原片长于 30 秒。第二轮的序号按第一轮的剪法计算。

~~~powershell
& $cli timeline suggest $p.id $p.revision '压缩到30秒，必留「灯塔」' --ripple | Out-File -Encoding utf8 first.json
& $cli timeline suggest $p.id $p.revision '金色字幕' --prior first.json | Out-File -Encoding utf8 second.json
$trial = & $cli timeline save-trial $p.id $p.revision '灯塔短版' second.json | ConvertFrom-Json
& $cli timeline trials $p.id
& $cli timeline trials $p.id $trial.id | Out-File -Encoding utf8 saved.json
& $cli timeline apply $p.id $p.revision saved.json --dry-run
~~~

下面的例子用第二份整句稿校准，要求第 1、2 行同进同出，第 6、7 行同进同出，并且一定保留第 4 行。省略 `--script-srt` 时从自动分组开始，`--group` 可重复传入。使用 `--unit lines` 时不要传原稿和组约束。

~~~powershell
& $cli timeline suggest $p.id $p.revision '压缩到30秒' --ripple `
  --script-srt '.\整句.srt' --group '1,2' --group '6,7' --must-keep 4 |
  Out-File -Encoding utf8 grouped.json
& $cli timeline apply $p.id $p.revision grouped.json --dry-run
~~~

MCP 的 `suggest_edit` 和 HTTP 建议接口共用 `compact` 对象。例如 `{"unit":"speech","atomic_groups":[[1,2],[6,7]],"must_keep":[4]}`。可选 `script_srt` 传整句 SRT 正文，或 `groups` 传覆盖全部显示行的有序分组，二选一。新建议的 `assemble.speech` 保存分组、必留行和帧数上限。调整 `lines` 时保留该字段，服务会在预检、保存和应用时复核。

MCP 与 CLI 可以接续同一份试剪建议。第一轮调用 `suggest_edit` 后，保留返回的完整 `structuredContent`。下一轮沿用工程 `id` 和 `revision`，把上一轮结果作为 `prior`，再传新的 `prompt`。也可以把这份结果保存为 UTF-8 JSON，交给 CLI 的 `timeline suggest --prior` 或 `timeline save-trial`。两个入口都会核对工程编号、版本和轮次。旧脚本仍可只传非空操作数组作为 `prior`，此时缺少前几轮的要求原文，结果不带 `rounds`。

`suggest_edit` 只给出建议。每轮的 `prompt` 是要求原文，`end` 是该轮结束时的累计操作数。核对后，可将结果中的 `ops` 和 `rounds` 连同 `id`、`revision`、`name` 交给 `save_edit_trial` 保存到本机。`read_edit_trials` 传工程 `id` 列出方案，加 `trial` 读取一份。如果返回 `ops: null`，说明当前时间线和剪前版本已不一致，只能查看预览。

比较两套已保存方案可用 `frameflow timeline compare-trials <工程编号> <方案A编号> <方案B编号>` 或 MCP 的 `compare_edit_trials`，参数为 `id,a,b`。结果中的 `a`、`b` 包含可播放的剪辑和文字稿，不含对话原文。`alignment=source` 时，`rows` 按原句 `source` 和出现次数 `occurrence` 配对，`a`、`b` 从 1 开始，`null` 表示该版缺少这次台词。其他情况下 `rows` 为空，`different_base` 表示剪前版本不同，`untracked` 表示无法追溯，`no_dialogue` 表示两版均无台词。

`timeline undo` 和 `timeline redo` 都需要工程编号和当前版本号。MCP 对应工具为 `list_timelines`、`create_timeline`、`get_timeline`、`suggest_edit`、`transcribe_timeline`、`edit_timeline`、`export_timeline`。CLI 与 MCP 的建议命令使用本地解析。导出返回任务编号，用 `get_task` 查询成片。

### 导入旁白和配乐

CLI 的 `import-audio` 和 MCP 的 `import_audio` 把一个音频文件转码到当前工作台资料库，返回时长和一条添加声音图层的操作。导入无需指定工程，也不会修改剪辑。先用 `health` 确认资料库，核对文件使用权后再导入。支持 WAV、MP3、M4A 等本机文件，需要 FFmpeg 和 FFprobe。

| `kind` | 转码和图层默认值 | 适合怎样使用 |
| --- | --- | --- |
| `narration`（默认） | 请求上限 128 MiB，图层最长 30 分钟，音量 100%，`voice:true`，不循环 | 从指定帧开始放旁白，长度最多为录音本身的帧数 |
| `music` | 请求上限 32 MiB，最多转码前 180 秒，音量 35%，`repeat:true` | 指定图层长度后循环铺满，可用 `duck:true` 避让主轨和旁白 |

下例沿用上文的 `$cli` 和已有工程 `$p`，先试一条从第 30 帧开始的旁白，再单独试一条覆盖全片的配乐。文件名请换成实际路径，预览输出用新文件。两次预检都保留当前工程版本。

~~~powershell
$p = & $cli timeline show $p.id --view summary | ConvertFrom-Json
& $cli import-audio .\旁白.wav --kind narration --start 30 --rights-confirmed |
  Out-File -Encoding utf8 voice.json
& $cli timeline apply $p.id $p.revision voice.json --dry-run --summary

& $cli import-audio .\配乐.mp3 --kind music --frames $p.frames --duck --rights-confirmed |
  Out-File -Encoding utf8 music.json
& $cli timeline apply $p.id $p.revision music.json --dry-run --summary
& $cli timeline preview $p.id $p.revision --proposal music.json --output .\配乐试听.mp4
~~~

**一起试听**时，合并两份输出中的 `ops`。保留这份文件可以直接调整图层，无需重复导入。

~~~powershell
$voice = Get-Content -Raw -Encoding utf8 voice.json | ConvertFrom-Json
$music = Get-Content -Raw -Encoding utf8 music.json | ConvertFrom-Json
@{ops = $voice.ops + $music.ops} | ConvertTo-Json -Depth 10 | Out-File -Encoding utf8 mix.json
& $cli timeline apply $p.id $p.revision mix.json --dry-run --summary
& $cli timeline preview $p.id $p.revision --proposal mix.json --output .\混音试听.mp4
~~~

MCP 示例为 `import_audio` 传 `{"file":"旁白.wav","kind":"narration","start":30,"rights_confirmed":true}`。把返回的 `structuredContent.ops` 原样作为 `edit_timeline` 的 `ops`，另传目标工程的 `id`、`revision` 和 `dry_run:true`。同一会话可用返回的 `proposal_id` 配合 `get_timeline` 的 `view:"layers"` 检查位置。MCP 抽帧不含音频，试听请用 CLI 的完整 MP4 预览。确认要应用后才去掉 `dry_run` 提交。

- 顶层 `id` 是音频编号，旁白和配乐的 `media` 都是 `{"music":"<音频编号>"}`。`duration_seconds` 为转码后音频的秒数，`frames` 为按 `fps:30` 换算的素材帧数，旧服务缺少秒数时按帧数折算。达到导入时长上限时请核对 `warning`。出错时若有 `audio_id`，表示已入库但时长未核实，先检查服务和 FFprobe。
- 图层实际使用的区间看 `ops[0].item.start` 和 `ops[0].item.frames`。起点默认 0，长度默认一遍素材，只取 30 分钟时间线内的部分。可传 `--start`、`--frames`、`--volume`（0–200）和仅限配乐的 `--duck`，MCP 使用同名字段。图层不会延长主轨。若配乐要从中途铺到片尾，长度用主轨帧数减起点。

### 从本机素材库配画面

用 `materials` 按文件名或署名查找本机图片、视频。已有素材可以直接复用 `items` 中的 `id`。下例演示导入一张有权使用的新图片，为已有字幕的工程配画面。

~~~powershell
& $cli materials --query 灯塔 --limit 5
$m = & $cli import-material .\灯塔.png --credit "本人拍摄" --rights-confirmed | ConvertFrom-Json
& $cli timeline suggest $p.id $p.revision "按顺序配画面" --material $m.id --line 1
~~~

MCP 对应工具为 `list_materials` 和 `import_material`。查找支持 `query`、`limit` 和 `offset`。导入需提供本机路径 `file`、授权确认 `rights_confirmed:true` 和可选署名 `credit`。在 `suggest_edit` 里传 `"broll":{"sources":[{"material":"<素材编号>"}],"lines":[1]}`。这些操作只使用连接的工作台。主视频任务仍用 `import_video` 导入。

省略 `--line` 会尝试处理全部台词，添加 `--inset` 可用画中画。重音检测的 `--backing` 指附加片段编号，包含文字和画中画在内，从 1 开始。省略时用首条可用配乐。

~~~powershell
& $cli timeline suggest $p.id $p.revision "按顺序配画面" --material "<素材编号1>,<素材编号2>" --line "1,3" --fade
& $cli timeline suggest $p.id $p.revision "标记重音" --backing 1 --gap 18
& $cli timeline suggest $p.id $p.revision "按标记配画面" --material "<素材编号1>,<素材编号2>"
~~~

有声工程可用下面的命令生成草稿。识别输出和本机 SRT 均可交给 `timeline apply`。核对后去掉 `--dry-run` 写入。自动识别生成的 JSON 携带工程编号和版本号，写入前会核对这两项。

~~~powershell
& $cli timeline transcribe $p.id $p.revision --language zh | Out-File -Encoding utf8 draft.json
& $cli timeline apply $p.id $p.revision draft.json --dry-run
& $cli timeline apply $p.id $p.revision .\口播.srt --dry-run
~~~

查找指定词时可先不做语音识别。需要独立时间码时加 `--align`。已有高亮的工程也可用 `--use-highlights` 读取已标注时段。两者互斥。未定位项只在 `matches` 中保留。检查 `ops` 非空后可继续试剪。

~~~powershell
& $cli timeline cleanup $p.id $p.revision --term "那个,就是" --line 1,3 --align --ripple | Out-File -Encoding utf8 cleanup.json
& $cli timeline apply $p.id $p.revision cleanup.json --dry-run
~~~

## 本机接口

请求基址为 `/api/studio`，使用同源请求和 `X-Frameflow: studio` 请求头。除另注外，POST 请求使用 JSON。位置和时长均用整数帧表示，每秒 30 帧。片段和附加项从 1 编号，播放头从 0 起算。

| 方法和路径 | 用途 |
| --- | --- |
| `GET /timelines`、`GET /timelines/{id}` | 工程列表、当前参数与版本号。单工程可选 `view`、`query`、`offset`、`limit`、`revision`，见[分页示例](#agent-查字幕和核对试剪) |
| `POST /timelines/{id}/inspect?revision=2` | 在查询参数中指定剪前版本号，JSON 请求体只传 `{"ops":[...]}`。按试剪后的顺序只读查询，支持同样的视图和分页参数，不写入工程 |
| `POST /timelines/{id}/reviews` | 传 `revision` 和 `review` 添加、更新、跟进、解决、重开或删除本地批注。`dry_run:true` 只校验。批注使用输出帧和画布千分比，位置变化会标记为 `stale` |
| `POST /timelines` | `kind` 支持 `blank`、`task`、`storyboard`、`import` |
| `POST /narration`、`POST /music` | multipart 首字段 `file` 为音频文件。返回 `id` 后向 `/timeline-source` 传 `{"music":"<音频编号>"}` 查时长。两种音频的限制见[导入旁白和配乐](#导入旁白和配乐) |
| `POST /timeline-source`、`POST /timeline-source/scenes` | 前者查询本机素材，音频和视频返回 `duration_seconds` 与 `frames`，后者用 `media`、`start`、`end` 和可选 `threshold`、`minimum` 识别原片切点 |
| `POST /timelines/{id}` | 提交 `revision` 和 `ops`，可加 `dry_run: true` 和 `summary: true`。预检返回剪前版本号。撤销或重做使用 `history` 替代 `ops` |
| `GET /timelines/{id}/trials`、`POST /timelines/{id}/trials` | 列出方案或提交 `revision,name,ops,rounds` 保存新方案 |
| `GET /timelines/{id}/trials/{trial}`、`DELETE /timelines/{id}/trials/{trial}` | 查看或移除方案。`trial.compatible` 为假时仍有 `preview`，`ops` 为 `null` |
| `GET /timelines/{id}/trials/{a}/compare/{b}` | 只读对比两份不同的试剪方案，返回两版预览、台词对应关系和工程版本号 |
| `POST /timelines/{id}/speech-groups` | 传 `revision` 与 `script_srt` ，只读返回 `groups`。打开工程时 `speech_groups` 为自动初分结果 |
| `POST /timelines/{id}/suggest` | 传 `revision`、`clip`、`playhead` 和 `prompt` 获取建议 |
| `POST /timelines/{id}/transcribe` | 传 `revision` 和 `language`（`zh`、`en`、`auto`），返回本机识别提案和逐句时间，无写入 |
| `POST /timelines/{id}/preview` | 传 `revision` 预览已保存版本，附加 `ops` 则预览建议，返回 MP4。提供 `sample_frames` 时返回含 `jpeg_base64` 的 JSON，空数组表示自动抽帧 |
| `POST /timelines/{id}/waveform/{clip}` | 传 `revision` 读取 600 个原声波形采样值 |
| `POST /timelines/{id}/filmstrip/{clip}` | 传 `revision` 读取 8 帧横排的 JPEG，仅供视频段使用 |
| `POST /timelines/{id}/mix` | 传 `revision` 和可选 `ops` 下载混音 M4A |
| `GET /timelines/{id}/srt` | 下载当前字幕 |
| `GET /timelines/{id}/transcript.srt` | 下载不含标题的主轨字幕 |
| `POST /timelines/{id}/phrase` | 传 `revision`、`line` 读取主轨电平。可选 `align:true` 和 `language:"zh"` 获取字词位置。仅 `audio:true` 返回本句的 Base64 编码双声道 PCM，48 kHz、16 位小端。CLI 用 `timeline phrase <id> <revision> <line>`，MCP 用 `inspect_phrase`，两者都只请求定位和电平 |
| `POST /timelines/{id}/export` | 传 `revision` 和 `rights_confirmed: true`，可选 `aspect` 和 `request_id`（UUID）。相同请求编号找回同一任务 |
| `POST /timelines/{id}/cleanup` | 传 `revision`，可选 `lines` 和 `terms` 数组、`fillers`、`repeats`、`ripple`、`align`、`language` 或 `use_highlights`。返回匹配和可试剪的操作，无写入。MCP 使用 `inspect_cleanup` |
| `GET /edits/{任务编号}`、`POST /edits/{任务编号}` | 查询导出进度、取消导出 |

读取工程时 `transcript` 按顺序返回 `start`、`end`、`text`。分句序号从 1 开始。操作 `import_srt` 接受 `srt` 字符串。操作 `edit_line` 接受 `line`、`text` 和可选的 `start`、`end`，清空文字可删字幕，省略 `line` 并填写起止帧可新增一句。操作 `cut_range` 接受主轨绝对帧区间 `[start,end)`。处理多句时从后往前剪，避免影响后续编号。

| 操作或参数 | 用法 |
| --- | --- |
| `excise` | `ranges` 是多个 `{start,end}`，全部按剪前帧位计算。`ripple:true` 联动未锁定的附加片段，接口默认关闭 |
| `set.audio_role`、`layer.item.content.audio_role` | 主轨或附加音频的角色名，最多 32 字。空白使用默认角色。该名称只影响显示和交接 |
| `assemble` | `lines:[3,1,3]` 按指定顺序组片。`padding` 为每侧留白帧数 0–60。`ripple` 与剪除含义相同 |
| `cut_words` | `line` 从 1 起算。`from` 与 `to` 是句内从 0 起算的 Unicode 标量位置，`start` 与 `end` 是主轨绝对帧。两个区间都不含终点。可选 `ripple:true`。先用 `dry_run:true` 核对结果 |
| `move_line` | 用 `line` 指定台词。`to_end:false` 移到片头，`true` 移到片尾。`ripple:true` 联动未锁定的附加片段，不改变总帧数 |
| `highlights` | 指定 `line` 和按时序排列的 `words` 数组。每项为 `{from,to,start,end}`，使用绝对帧。空数组清除该句高亮。`transcript` 返回绝对帧，工程内部 `clips[].cues[].words` 以片段起点为 0 |
| `cut_phrases` | `cuts` 可包含 1–120 个 `{line,from,to,start,end}`，位置均按剪前版本计算。可选 `ripple:true`。MCP 的 `inspect_cleanup` 会返回已定位的剪词操作，将非空 `ops` 与同一版 `revision` 传给 `edit_timeline`，先用 `dry_run:true` 预览 |
| `split_line`、`merge_lines` | `line` 是句号。分句另传绝对帧 `at` 和断开前的 Unicode 标量数量 `offset`，合并将指定句接到下一句之前 |
| `slice_at`、`mark`、`keyframe` | 都传 `clip`。分镜给片内升序 `points`，标记给 `at` 和 `text`，关键帧给 `at` 和 `camera:{zoom,x,y}` |
| `paste_keys` | 传目标 `clip`、片内起点 `at` 和 `keys:[{at,camera:{zoom,x,y}}]`。组内偏移从 0 严格递增。普通粘贴只插入中间点，`fit:true` 时用 `at:0` 将 2–26 个取景按比例铺满整段 |
| `set` | `fit` 为 `cover`、`contain` 或 `blur`。`mirror` 为布尔值。`transition_frames` 控制入场转场，`grade` 含 `brightness`、`contrast` 和 `saturation` |
| `layer_control`、`layer_split`、`layer_trim`、`layer_order` | `index` 从 1 开始，分别传 `locked` 或 `hidden`、片内 `at`、`left` 和 `right`、目标 `to`。音频的 `voice` 和 `duck` 互斥 |
| `title` | 给定 `start`、`frames`、`text`、`preset`。预设为 `opening`、`chapter`、`lower_third` 或 `highlight`。保存为普通文字层 |
| `layer.item` | 画中画 `content.cover` 为真时裁满画布。文字 `content.plate` 可选 `plain`、`ink`、`moss` 或 `sun`。可选的 `animation` 放在 `item` 下，和 `content` 同级。入退场 `enter`、`exit` 可选 `none`、`fade`、`top`、`bottom`、`left`、`right`，时长字段为 `enter_frames` 和 `exit_frames`。分割后保留的 `offset` 和 `span` 是原动效的起始偏移与总长 |
| `suggest` 配画 | 单独使用本机配画指令并传 `broll: {sources:[{material:"UUID"},{task:"UUID"}],lines:[1,3],inset:false,fade:true}`。按标记时省略 `lines`。返回普通画中画操作，确认前不写入工程 |
| `suggest` 重音 | 本机指令 `标记重音`，可传 `accents: {index:1,gap:18}`。间隔范围 8–150 帧。返回主轨 `mark` 操作 |
| `suggest` 请求 | `prior` 接受前一份草稿操作。传 `ripple:true` 开启联动。模型需 `model:true`、`consent:true`，带逐句文字稿需额外传 `dialogue:true` |
| 版本管理 | 提交当前 `revision` 和 `version` 对象，不能同时编辑。`{"action":"save","name":"粗剪"}` 保存，`{"action":"restore","revision":3}` 恢复标记为 v3 的版本，换成 `forget` 移除。恢复支持 `dry_run`。CLI 对应 `timeline save-version`、`timeline restore-version` |

一次写入支持 1–120 个操作。每一步都要满足时间线约束，失败时整批不写入。单个工程最长 30 分钟，主轨最多 120 段，附加项最多 100 个，其中画中画与音频合计最多 32 个。速度为 50–200%，音量为 0–200%，缩放为 100–300%。完整结构见 [Rust 时间线定义](../src/studio/editor/timeline.rs)，可执行请求示例见 [剪辑联调测试](../tests/editor_smoke.py) 和 [组片测试](../tests/editor_story.py)。
