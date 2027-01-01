# Frameflow 的画面批注、运镜复用与版本核对

参考 [MotionHarness 的 cabed67 版本](https://github.com/MotionHarness/motionharness/tree/cabed67cf0f42bad48cc9c747d896368ab8a7f0a)，Frameflow 把画面反馈、复用运镜和核对旧版接入了现有的 Rust 时间线与 FFmpeg 渲染流程。工作台、命令行和 MCP 读取同一个本机工程。

## 试一次完整流程

1. 打开一份有两段静止取景的工程。在「版本」中保留当前版，记为「原剪」。此时工程版本号会递增。
2. 按 `I`、`O` 选中需要修改的片段，按 `R`，点「取帧并圈选」，写下要调整的位置。保存后用「复制给 Agent」取得带版本号的请求。
3. 让 Agent 核对批注后试剪 `第1段推近回落到150%；第2段套用第1段运镜`。允许查看画面时，用同一条批注分别核对当前版和建议版。确认取景合适后再应用。
4. 在「版本 → 原剪」点「合成预览」，可直接回看原片的剪法和混音。Agent 也能[查两版从哪一行开始不同](TIMELINE.md#只读核对命名版本)。确认改动后，用最新工程版本记录批注结果。

## 采用的原则

### 统一的时间语义

[时间映射](https://github.com/MotionHarness/motionharness/blob/cabed67cf0f42bad48cc9c747d896368ab8a7f0a/docs/architecture/audio-and-time.md)强调预览和渲染共用时间基准。Frameflow 沿用 30 fps 的整数帧，工程位置从 0 起算，片内位置等于工程帧减去片段起点。静音抽帧只合成到最后一个请求帧，同时保留原片长对应的运镜、转场和字幕时钟。要看剪口，可传 `sample_frames:[59,60]`。

### 先提案，再写入

Agent 的编辑链路保持四步结构。

1. `get_timeline` 读取版本、时长和需要的分页内容
2. `suggest_edit` 或 `inspect` 生成只读结果
3. `preview_timeline` 用同一版本核对画面
4. `edit_timeline` 复用已核对的操作并写入

每一步都绑定工程编号和版本号。版本冲突会停止写入，调用方需要重新读取后再决定下一步。

### 带位置的画面批注

参考 [AI 标记的上下文设计](https://github.com/MotionHarness/motionharness/blob/cabed67cf0f42bad48cc9c747d896368ab8a7f0a/docs/design/ai-markers.md)，Frameflow 分开保存用户的要求和用于定位的画面信息。取景和图层编号可以帮助查找目标，具体要改什么仍需结合用户圈选和文字判断。

| 数据 | Frameflow 语义 |
| --- | --- |
| 时间 | `start` 和 `end`，使用绝对帧，区间为左闭右开 |
| 位置 | `region` 使用画布千分比坐标，点选时 `width` 和 `height` 为 0 |
| 用户要求 | `text`，最多 500 个字符 |
| 工程内短编号 | `number` 从 1 开始递增，写入已有批注仍需原有的 UUID |
| 防止过期 | `request_version` 和当前工程 `revision` |
| 处理结果 | `progress`、`resolve`、`reopen`、`delete` |
| 画面证据 | 由相同 `revision` 的 `preview` 抽取指定帧，避免浏览器未完成 seek 时截错画面 |

Studio 的 **画面批注** 入口支持当前帧或选区、合成帧预览、点选和框选、处理记录以及复制给 Agent。批注显示在时间线的独立行，不会写入成片、模板或普通剪辑历史。

MCP 侧使用 `get_timeline` 的 `view:"reviews"` 读取批注，使用 `review_timeline` 新建、更新、记录进度、完成、重开或删除。位置发生变化时，服务会标记批注为过期。完成过期批注必须显式确认已经重新核对画面。

### 同一帧上的多条批注

在同一帧给字幕、构图各留一条要求。时间线会显示「2 条」，点击后只列出这一组。选择「全部批注」可回到整个工程。在搜索框输入 `#02` 可精确找到第二个创建的编号。缩放时间线时，相邻的编号会随空间变化分开或合并，编号下方的细线仍标示各自的实际区间。

短编号沿用[标记的工程内编号约定](https://github.com/MotionHarness/motionharness/blob/cabed67cf0f42bad48cc9c747d896368ab8a7f0a/docs/design/ai-markers.md)。即使修改要求、重新定位或重开批注，编号也保持不变。删除后不重复分配。旧工程按批注原来的存储顺序补号，查看和预检均不改写工程文件。另存工程的编号从头开始。

交接时说清工程和短编号，例如「核对《海岬的一天》的批注 #03」。Agent 可以[按短编号查询](TIMELINE.md#用视觉批注交接画面问题)，再用返回的 UUID 和要求版本抽帧或提交回复。

### 跨剪口核对与找回原片

批注覆盖多个镜头时，点「起点」「中间」「末帧」查看各自的合成画面。每一帧都标明所在片段和片内帧号。字幕行、文字层、叠画层和转场按所选帧计算。切到中间或末帧再点「回到时间线」，播放头停在刚核对的帧，选区仍覆盖整条批注。只有起点显示圈选。

假设原批注在第 10–50 帧，剪掉开头 5 帧后，原素材可能还完整保留在第 5–45 帧。「核对新位置」会把原圈选放在候选起点上，方便检查运镜或叠画是否已经改变。遇到相同原片多次出现，要先选定一次。取消核对会保留原批注，点「保存新位置」才会更新它。画幅变化、变速或区间中间被剪掉时，改用播放头或选区手动定位。

这部分借鉴源时间投影的做法。工程仍用帧号定位，源位置保留到百分之一帧，逐段核对素材、速率和被覆盖的区间。候选只在读取时计算，不复制批注，也不会随剪辑自动迁移。详见[批注接口](TIMELINE.md#用视觉批注交接画面问题)。

### 运镜快照

参考[关键帧剪贴板](https://github.com/MotionHarness/motionharness/blob/cabed67cf0f42bad48cc9c747d896368ab8a7f0a/docs/architecture/keyframe-clipboard.md)，复制时记录相对于首个取景的帧距和取景值。即使删掉来源关键帧，仍可以粘贴。普通粘贴保留间距，整段适配按目标长度重算位置。重叠、越界或会覆盖已有运镜时，整组拒绝。平滑推近和推近回落也使用可编辑的 `paste_keys` 操作，预检、A/B 对比、应用和撤销走相同的路径。

### 命名版本和素材

参考 [Checkpoint 的保存和恢复流程](https://github.com/MotionHarness/motionharness/blob/cabed67cf0f42bad48cc9c747d896368ab8a7f0a/products/cli/core/src/host/checkpoints.rs)，Frameflow 用命名版本保留剪法。查询和预览时同时核对当前 `revision` 与目标 `saved_revision`。恢复使用同一份快照，可撤销。命名版本共用原始素材，不能替代素材备份。

- 从旧版继续剪时，Studio 的「另存工程」、CLI 的 `timeline branch-version` 与 MCP 的 `branch_timeline` 都由服务端从该快照[建立独立副本](TIMELINE.md#从命名版本另存工程)。副本记录来源，不继承批注、试剪方案和历史。创建时原工程若有改动，服务会拒绝另存
- 本机工程记录保存剪辑参数、字幕、图层、命名版本和本机批注。导出的时间线 JSON 只含当前剪法
- 素材目录通过稳定的本机引用提供文件名、尺寸和媒体能力
- 导出任务保存受理时的工程版本和画幅
- [交接 ZIP](EPISODES.md#用-agent-保存交接文件) 包含成片和工程快照等文件，排除本机批注与历史。CLI 和 MCP 交接不带源素材，工作台可为单画幅包单独选择附源素材

### 让一版剪辑能独立带走

参考 [MotionHarness 的归档与清单校验](https://github.com/MotionHarness/motionharness/blob/cabed67cf0f42bad48cc9c747d896368ab8a7f0a/products/cli/core/src/host/archive.rs)，Frameflow 让当前剪法或某个命名版本直接生成[可编辑工程 ZIP](EPISODES.md#换机继续剪)。选择命名版本时，当前工程号和版本号负责检查是否过期，所选剪法自己的版本号写入快照。用户能先看清这版究竟要带哪些完整素材。

| ZIP 内文件 | 用途 |
| --- | --- |
| `project.json` | 一份时间线快照，保留剪辑参数和素材引用，最多 4 MiB |
| `sources/` | 按主轨、替代音源、叠画和声音层收集，按本机素材引用去重，最多 298 份 |
| `manifest.json` | `frameflow.project.v1` 清单，记录快照和各原件的名称、字节数和 SHA-256 |

工程 ZIP 不需要成片任务。打包时边写入边生成清单。CLI 和 MCP 在文件落到指定名称前复查内容与目标版本，接收方也能离线检查。导入时服务按剪辑所需的引用逐项比对，使用新编号在临时目录验证媒体，全部通过后才写入新工程。这套格式由 Frameflow 自行定义，不直接读写 MotionHarness 文件。

本次沿用本机资料库和现有工程格式，未引入 MotionHarness 的运行时、云端评审或外部剪辑软件桥接。

## 快速验证

```powershell
cargo test --locked
cargo build --locked --bins
$server = ".\target\debug\frameflow.exe"
python tests/agent_timeline.py $server
python tests/editor_review_flow.py $server
python tests/editor_motion.py $server
python tests/editor_reviews_ui.py $server
python tests/editor_story_ui.py $server
python tests/editor_package.py $server
python tests/editor_package_ui.py $server
```

这些测试在临时资料库中生成样片。依赖见[开发指南](DEVELOPMENT.md)。测试分别核对命名版本、批注隐私、渲染像素、网页交互和实际播放结果。
