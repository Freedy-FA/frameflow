# frameflow 开发与接入

[返回首页](../README.md) · [时间线操作](TIMELINE.md#cli-与-mcp) · [分发接口](DISTRIBUTION.md#cli-和-mcp)

网页、`frameflow` 命令行和 `frameflow-mcp` 共用本机工作台的任务与工程。先[启动服务](../README.md#从源码运行)，再在另一个终端运行客户端。下文的命令以仓库根目录、PowerShell 7 和 Windows 为例。Linux 与 macOS 使用对应的无扩展名程序。

## 接手开发

改工作台源码时，请先读源码根目录的 `AGENTS.md`。`docs/dev/MAP.md` 按功能列出实现和回归测试，`ARCHITECTURE.md` 说明数据归属与并发写入，`EDITOR.md` 用粘贴运镜演示怎样追踪一次修改。继续上次的工作时，再看同目录的 `HANDOFF.md`，用当前工作树复核。以上文件随源码维护。

改动开发文档或测试入口后，在源码根目录运行 `python tests/agent_context.py`。它用 Python 标准库离线检查链接、标题、导航和 CI 中的 Python 测试索引。业务行为另按下方[验证指南](#验证)检查。要让 Agent 操作视频，请读[剪片指南](AGENT.md)。

## 配置

如需改变默认值，将项目根目录的 `.env.example` 复制为 `.env`，修改后重启服务。CLI 和 MCP 客户端从进程环境读取 `FRAMEFLOW_URL`。若使用其他端口，请在启动客户端的环境中设置该变量。

| 变量 | 默认值 | 用途 |
| --- | --- | --- |
| `FRAMEFLOW_DATA` | `./data` | 服务的媒体、任务、工程和配置。不同服务实例请使用独立目录 |
| `FRAMEFLOW_PORT` | `8787` | HTTP 服务端口。服务绑定 `127.0.0.1` |
| `FRAMEFLOW_URL` | `http://127.0.0.1:8787` | CLI 和 MCP 连接的地址。单次 CLI 调用也可在子命令前指定 `--server` |
| `FFMPEG_COMMAND`、`FFPROBE_COMMAND` | `ffmpeg`、`ffprobe` | 对应的可执行文件名或绝对路径 |
| `UPLOAD_MAX_MIB` | `2048` | 单次上传上限，单位 MiB，范围 1–16384。重连时按整个 ZIP 计算 |
| `FRAMEFLOW_WHISPER_CLI` | 同目录的 `whisper-cli` | 可选的本机字词定位程序。参见[离线语音识别](TIMELINE.md#可选的离线语音识别) |
| `FRAMEFLOW_PUBLISH_BROWSER` | 自动发现 | 分发所用的 Chrome、Edge 或 Chromium 路径 |
| `PEXELS_API_KEY` | 空 | 可选的 Pexels 视频搜索密钥，仅供本机服务读取 |

旧配置中的 `VIDEO_WORKBENCH_DATA` 仍可使用。两者同时设置时优先读取 `FRAMEFLOW_DATA`，已有工程无需迁移。

Windows 的 `启动AI工作台.cmd` 使用 `8788` 和 `data/ai-studio`。启动脚本可能会复用已运行的服务或已有的二进制文件。调试源码时，建议直接用 `cargo run --locked --bin frameflow`，确认终端输出的地址和数据目录。不要公开私有模型配置、浏览器账号目录或 `.env`。

## 命令行

### Agent 操作指南

运行 `frameflow agent-skill` 可离线输出 [SKILL.md](../.agents/skills/frameflow/SKILL.md) 的 Markdown 原文。两个客户端编译时都内嵌这份文件，发行包同时包含项目技能目录。更新指南后用 `cargo build --locked --bins` 重建，重启已有的 MCP 会话，再用 `python tests/mcp_session.py target/debug/frameflow.exe` 核对两个入口与源文件一致。接入示例见[用 Agent 剪一条口播](AGENT.md)。

### 连接工作台

同一个 `frameflow` 程序负责启动服务和执行客户端命令。直接运行或使用 `frameflow serve` 启动本地服务，在另一个终端运行下列命令。用 `frameflow --help` 查看完整列表。

```powershell
cargo build --locked --bins
$cli = ".\target\debug\frameflow.exe"
$env:FRAMEFLOW_URL = "http://127.0.0.1:8787"
& $cli health
& $cli list --summary --limit 5
& $cli timeline show
```

若使用解压的程序包，在包目录把 `$cli` 设为 `".\frameflow.exe"`，跳过构建命令。`health` 保留配置中的 `data_dir`，并用 `data_dir_absolute` 给出服务端绝对路径。不同目录下运行的服务都可能显示 `./data`，操作前请核对绝对路径和端口。

### Agent 查询和等待任务

只想知道任务是否结束时，用下表的简版查询，避免把镜头表、字幕、工程和发布清单读入上下文。CLI、MCP 和服务端需要一起更新。请把 `<id>` 换成任务编号。

| 目的 | CLI | MCP 工具和参数 |
| --- | --- | --- |
| 找最近 5 条成片 | `list --stage ready --limit 5` | `list_tasks` 传 `{"stage":"ready","limit":5}` |
| 首次提交后没收到回复，按请求编号查导出 | `list --request-id <uuid>` | `list_tasks` 传 `{"request_id":"<uuid>"}` |
| 只查一次 | `get <id> --summary` | `get_task` 传 `{"id":"<id>","summary":true}` |
| 继续等已有任务 | `wait <id> --timeout-seconds 15` | `wait_task` 传 `{"id":"<id>","timeout_seconds":15}` |
| 续等同一任务的最新转码 | `wait <id> --latest-render` | `wait_task` 传 `{"id":"<id>","latest_render":true}` |
| 查镜头、文案或完整快照 | `get <id>` | `get_task` 传 `{"id":"<id>"}` |

`list --summary` 或 `list_tasks` 的 `summary:true` 会按更新时间倒序返回一页。指定 `stage`、`request_id`、`limit` 或 `offset` 也会启用分页。默认每页 20 条，最多 100 条。用返回的 `next_offset` 作为下一页的 `offset`，到 `null` 结束。列表随任务更新重排，跟进某个任务时请保留它的 `id`。

CLI 和 MCP 的分页、单条摘要和等待结果只保留任务摘要字段。服务附带的工程、分析内容、发布清单和自带预览链接会被丢弃。任务状态与 `busy` 矛盾、结果不符合筛选条件或下一页位置有误时，客户端会报 `invalid_response`。

`analyze`、`render`、`timeline export` 默认返回任务。加 `--wait` 会等到任务空闲并返回摘要，默认等 300 秒，可用 `--timeout-seconds` 调整到 1–86400 秒。MCP 对应的 `analyze_video`、`render_video`、`export_timeline` 可传 `wait_seconds`，单次 1–30 秒。独立的 `wait_task` 默认等 15 秒。时间线导出有独立的任务编号，后续查询使用它的 `id`。

**防止断线后重复导出。** 提交前生成一个 UUID 并保存到调用方的任务记录。CLI 传 `--request-id`，MCP 和 HTTP 传 `request_id`。已经拿到 `task_id` 时直接续等。首次响应丢失时，先核对资料库，按上表用请求编号查询。找到记录就用 `items[0].id` 等待。若尚无记录，用相同的请求编号、工程、版本和画幅[重试原请求](TIMELINE.md#cli-与-mcp)。不同画幅请分别生成编号。

时间线导出和新版普通渲染的成片摘要提供 `aspect`。服务检查文件存在且非空后才返回绝对路径 `output_path`，单条 CLI 和 MCP 查询还会提供 `preview_url`。历史状态 `stage` 可能仍是 `ready` 或 `packaged`，若文件已移走或为空，摘要会返回 `output_error` 和空的 `output_path`。这项检查不解码视频。分发结果仍需单独核对账号回执。

**区分原导出与转码。** 带 `request_id` 的时间线任务即使后来转码，列表摘要、单条摘要和默认等待仍指向原导出（`output_kind: "timeline_export"`）。`render --wait` 和带 `wait_seconds` 的 `render_video` 返回转码文件（`output_kind: "render"`）。若错误中带 `latest_render: true`，续等时也要传这个选项。所选文件缺失时不会用另一份替代。未带请求编号的普通任务仍优先返回最近的转码。

**在同一 MCP 会话里跟进多条任务。** 初始化后，`wait_task` 和带 `wait_seconds` 的调用可以同时等待，合计最多 16 个。等待期间仍能查任务、发 `ping`，回复按 JSON-RPC 的 `id` 匹配。若只想停止某一次等待，发送 `notifications/cancelled`，将 `params.requestId` 设为那次调用的 JSON-RPC 编号。不要传任务编号或导出的 `request_id`。取消等待不会停止已提交的分析或渲染，也不影响其他等待者。

CLI 加全局选项 `--json-errors` 后，失败时退出码非零，标准错误输出一行 JSON。MCP 失败时读取 `isError: true` 和 `structuredContent`。两者提供 `code`、`message`、`hint`，HTTP 错误还提供 `http_status`。

| 错误码 | 下一步 |
| --- | --- |
| `wait_timeout` | 任务没有被取消。用返回的 `task_id` 继续等待，避免重复提交 |
| `wait_limit` | 本次调用未提交任务。等会话里其他等待结束后再发起本次调用 |
| `task_failed` | 用 `task_id` 查看 `last_error`，排查后再决定是否重试 |
| `output_unavailable` | 用 `get <id>` 核对所选输出是否生成过。指定 `--latest-render` 时，仅导入、分析或导出过原版的任务没有转码可取。若已有路径，请核对资料库并恢复文件 |
| `conflict` | 重读工程或任务，核对变更后重新预检 |
| `invalid_arguments` | 对照 `--help` 或 `tools/list`。MCP 预检用布尔值 `"dry_run":true`，字符串、空值或拼错的参数会被拒绝 |
| `unreachable`、`invalid_response` | 检查服务进程、端口和 `FRAMEFLOW_URL`。如果返回了 `project_id`，写入可能已经成功，请用 `frameflow timeline show` 或 `list_timelines` 核对该工程和版本，避免重复写入 |

HTTP 客户端可读 `GET /api/tasks/summary?limit=5&offset=0&stage=ready` 和 `GET /api/tasks/{id}/status?wait_seconds=15`。后者默认立即返回，最多等 30 秒。到时仍为 `busy:true` 时可以继续查询。CLI 和 MCP 会在自己的等待期限到达时报告 `wait_timeout`。

HTTP 续等转码用 `GET /api/tasks/{id}/status?wait_seconds=15&latest_render=true`。任务已空闲但没有转码时，状态中有 `output_error`，CLI 和 MCP 续等会报 `output_unavailable`。任务失败或中断时先处理 `task_failed`。

**核对预览版本。** 新版服务为转码摘要提供 `render_id`，CLI 和 MCP 将它放入 `preview_url`。同一任务再次转码成功后，旧的 `GET /api/tasks/{id}/preview?render_id=<旧编号>` 返回 409。请重查任务，确认画幅与路径后再打开新链接。原导出用 `?original=true`，不能与 `render_id` 同时使用。不带参数的预览仍优先播放最新转码。

旧服务未提供 `render_id` 时，转码链接仍会随最新转码变化。需核对某一次转码时，请使用摘要中的 `output_path` 或同步更新服务和客户端。若旧服务无法标明带请求编号的输出类型，或忽略时间线视图和筛选参数，客户端会返回 `invalid_response`。

CLI 和 MCP 也会检查编辑预检、正式编辑、从命名版本新建工程和重连工程包的摘要。服务若在请求摘要时返回完整工程，客户端会拒绝该回包，不输出台词，也不自动重试。预检不会写入工程。

### 导入、分析与试剪

把视频命名为 `input.mp4`，配套的 UTF-8 台词文件命名为 `input.srt`。此例假设视频超过 30 秒，台词包含「灯塔」。

**旧脚本迁移**　升级服务、CLI 和 MCP 后，可删除 `--rights-confirmed`、`--model-consent`、`--confirm-publish`。MCP 和 HTTP 请求不再需要 `rights_confirmed`、`model_consent`、`consent`、`approved` 或 `confirm_publish`。旧接口接受原先的布尔字段，即使传 `false` 也不会阻止操作。仅需在本机处理时，选择本机测量或本机剪辑，合成时传 `targets: []`，不要调用 `dispatch`。

```powershell
$video = & $cli import .\input.mp4 --title "海岬的一天" | ConvertFrom-Json
& $cli analyze $video.id --scene-threshold 0.24 --min-shot-seconds 0.45 --wait
if ($LASTEXITCODE) { throw "请先核对任务 $($video.id) 的状态" }
```

若要重新分析已保存镜头方案的视频，先核对当前方案和 `updated_at`，用 `--expected-updated-at` 传入原值。镜头边界改变会清空旧的配素材方案。遇到 HTTP 409，请重新读取后核对版本。

```powershell
$p = & $cli timeline new $video.id --original | ConvertFrom-Json
$p = & $cli timeline apply $p.id $p.revision .\input.srt --summary | ConvertFrom-Json
& $cli timeline suggest $p.id $p.revision '压缩到30秒，必留「灯塔」' --ripple |
  Out-File -Encoding utf8 proposal.json
& $cli timeline apply $p.id $p.revision proposal.json --dry-run --summary
& $cli timeline show $p.id --revision $p.revision --proposal proposal.json --query 灯塔 --limit 5
```

这里新建了工程并导入字幕。接着生成建议、预检时长，并查询试剪后保留的「灯塔」台词。检查 `proposal.json` 后，在 `timeline apply` 命令中去掉 `--dry-run` 才会应用试剪。要映射整句原稿、指定组、对比方案或撤销，请看[时间线 CLI 示例](TIMELINE.md#cli-与-mcp)。

### 从本机视频生成 Skill 草稿

```powershell
& $cli study $video.id --local --source visual | Out-File -Encoding utf8 local.json
Get-Content -Raw -Encoding utf8 local.json
```

| `--source` | 所需输入 |
| --- | --- |
| `auto` | 默认优先取时间线成片的主轨分段，普通视频用本机分析 |
| `visual` | 完成拆镜的视频，使用画面切点 |
| `timeline` | 时间线成片，复用导出时的主轨分段 |
| `markers` | 一条带动作标记的时间线成片，同时保留镜号、动作文字和镜内帧偏移 |

检查时长、画幅和动作文字后，运行 `& $cli save-skill local.json $video.id`，再用 `& $cli skills` 查看结果。多条参考片按原顺序提供编号。`--local` 不发送模型请求。

`study` 会把采样信息发给配置的模型，`plan-with-skill` 会调用模型写分镜。仅在本机测量时用 `study --local`。`--transcribe` 和 `--listen` 会额外发送音频。详见[模型和音频处理范围](CREATION.md#音频与隐私)。

### 封面和本地打包

`covers` 接受已裁成 3:4 或 4:3 的 JPG、PNG。下例的 `publish` 会创建本地素材包，供人工核对。

```powershell
& $cli covers $video.id --portrait .\3x4.jpg --landscape .\4x3.jpg
& $cli publish $video.id --platform douyin
```

`dispatch` 会按指定的账号和模式上传。`accounts` 查看账号，`deliveries` 查看队列和回执，`cancel-delivery` 取消尚未开始的任务。操作前请阅读[分发模式和上传范围](DISTRIBUTION.md)。

## MCP 与 HTTP

让 MCP 客户端以本仓库为工作目录，运行 `cargo run --locked --bin frameflow-mcp`，或直接启动编译好的 `frameflow-mcp`。协议是通过标准输入输出传输的逐行 JSON-RPC。导入时，文件路径必须能被 MCP 进程读取。

先发送 `initialize` 和 `notifications/initialized`，再调用 `health` 核对服务。若端口指向网页或其他服务，收到 `invalid_response` 时先检查 `FRAMEFLOW_URL`。调用工具后先看 `result.isError`，再读 `result.structuredContent`。初始化后的会话把数组放在 `items` 字段中，例如空工程列表返回 `{"items":[]}`。对象保留原有字段，`content[0].text` 为同一份 JSON。跳过初始化、直接发 JSON 行的旧脚本仍能读取原有数组。

| 用途 | 工具与参数 |
| --- | --- |
| Agent 操作指南 | `get_agent_skill` 传 `{}`，从 `structuredContent.markdown` 读取，无需连接工作台。火柴人创作可用 `get_stickman_skill` 读取独立指南 |
| 服务和任务 | `health`、`list_tasks`、`get_task`、`wait_task`、`import_video`、`resolve_douyin`、`analyze_video`、`render_video` |
| 本机素材 | `list_materials` 和 `import_material` 用于[选择配图和视频](TIMELINE.md#从本机素材库配画面)。HTTP 可读 `GET /api/materials/summary?query=灯塔&limit=5&offset=0` |
| 内置素材 | `list_video_skills` 的 `material_pack` 可传给 `install_skill_materials` 的 `pack`。CLI 用 `frameflow skill-materials stickman` 载入[六段火柴人动画](CREATION.md#火柴人白板讲解)，或换用 `coast` 载入海岸插画。返回 `skill` 的编号和版本、`items` 和 `plan` |
| 旁白和配乐 | [`import_audio` 或 CLI `import-audio`](TIMELINE.md#导入旁白和配乐) 导入本机音频，返回时长和可直接试剪的 `ops`。用 `edit_timeline` 传工程编号、版本和 `dry_run:true` 预检 |
| 本机节奏 | `measure_videos` 接受 `references` 和 `source`。核对后用 `save_video_skill` 保存 `rules`、`aspect`、`level`、`timing`、`markers` 和原序的 `references` |
| 模型分析和分镜 | `study_videos` 和 `plan_with_skill` 使用配置的模型，本机测量用 `measure_videos`。`list_video_skills` 列出可复用模板 |
| 火柴人导演 | CLI `frameflow director` 和 MCP `stickman_director` 共用 `/api/studio/director`。先 `catalog`，再 `plan`、`prompts`、`preview` 或 `sample`，审看后才用 `take` 和 `render`。A 模式用 `generate` 调用视频模型生成单镜。详细步骤见[火柴人导演 Skill](../.agents/skills/directing-stickman-videos/SKILL.md) |
| 剪辑与试剪 | `get_timeline`、`suggest_edit`、`edit_timeline`、`preview_timeline`、`save_edit_trial`、`compare_edit_trials`，详见[查字幕和核对试剪](TIMELINE.md#agent-查字幕和核对试剪) |
| 画面批注 | `get_timeline` 传 `view:"reviews"`，再用 `review_timeline` 管理带绝对帧和画布坐标的本机批注，详见 [MotionHarness 内化说明](MOTIONHARNESS.md) |
| 命名版本 | `get_timeline` 传 `view:"versions"`，用当前 `revision` 和所选 `saved_revision` [只读检查或预览历史剪辑](TIMELINE.md#只读核对命名版本) |
| 接手已有剪辑 | `read_edit_trials` 传 `trial` 和 `summary:true`，重新获取兼容方案的编号。用 `compare_edit_trials` 的 `unmatched:true` [查看只有一版保留的台词](TIMELINE.md#换会话继续试剪) |
| 本地交付 | `export_timeline` 完成后，用 `save_handoff` 传成片任务编号数组和新路径，[保存 SRT 或 ZIP](EPISODES.md#用-agent-保存交接文件) |
| 换机剪辑 | `pack_timeline` 按工程版本打包完整原件，`relink_timeline` [离线检查或导入](EPISODES.md#换机继续剪) |
| 封面和打包 | `set_covers` 接受任务 `id` 和 `portrait`、`landscape` 中的至少一项。`prepare_publish_package` 创建本地包 |
| 分发和回执 | `list_publish_accounts`、`dispatch_video`、`list_deliveries`、`cancel_delivery`、`refresh_receipts` |

工作台接口 `/api/studio/` 要求请求头 `X-Frameflow: studio`。素材检索和粗剪见[素材接口](CREATION.md#素材接口)。对任务封面使用 `POST /api/tasks/{id}/covers`，multipart 字段为 `3x4` 和 `4x3`，移除时传 `remove-3x4=true` 或 `remove-4x3=true`，未传的槽位保持不变。打包请求的 `metadata` 可携带 `title`、`description` 和 `tags`。写入文案、封面或素材包时可带 `expected_updated_at` 防止覆盖其他窗口的改动。

## 验证

在仓库根目录执行。Rust 检查需要 rustfmt 和 Clippy，网页脚本语法检查需要 Node.js。

```powershell
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
Get-ChildItem web/*.js, src/studio/distribution/form.js | ForEach-Object {
    node --check $_.FullName
    if ($LASTEXITCODE) { throw $_.Name }
}
```

两项额外测试分别使用 FFmpeg 和本机浏览器模拟页。需要 FFprobe、libx264 以及 Chrome、Edge 或 Chromium。模拟页在本机运行。

```powershell
cargo test --locked --lib -- --ignored --test-threads=1
```

端到端测试需要 Python、requests、jsonschema、FFmpeg 和 FFprobe。浏览器用例还需要 Playwright 和可用的 Chromium 浏览器。Windows 可以设置 `$env:FRAMEFLOW_BROWSER = "msedge"`。下例在临时资料库验证分组、超时回退、动作标记、源素材重连与刷新。

```powershell
cargo build --locked --bins
$server = ".\target\debug\frameflow.exe"
python tests/mcp_session.py $server
python tests/agent_tasks.py $server
python tests/skill_materials.py $server
python tests/skill_materials_ui.py $server
python tests/agent_timeline.py $server
python tests/editor_review_flow.py $server
python tests/editor_reviews_ui.py $server
python tests/editor_motion.py $server
python tests/editor_story_ui.py $server
python tests/editor_groups.py $server
python tests/editor_package.py $server
python tests/editor_package_ui.py $server
python tests/editor_groups_ui.py $server
python tests/episodes_ui.py $server
```

可选的真实客户端测试用 Python 的 `mcp` 包（本机验证版本为 2.3.0）。安装后运行 `python tests/mcp_sdk.py $server`，会在临时资料库核对试剪摘要，并发导出三种画幅，重试后检查任务数、完整解码三份成片，并核对 ZIP 内的视频。`tests/mcp_session.py` 仅需 Python 标准库，使用本机模拟服务检查心跳、并发等待、取消、超时、下载中断和同名文件冲突。

更多用例见 [tests](https://github.com/Freedy-FA/frameflow/tree/main/tests) 和 [CI 检查清单](https://github.com/Freedy-FA/frameflow/blob/main/.github/workflows/ci.yml)。`editor_speech.py` 和 `episode_workshop.py` 另需本地模型或试剪素材，具体参数见各脚本开头。
