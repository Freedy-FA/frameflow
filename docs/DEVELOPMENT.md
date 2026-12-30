# frameflow 开发与接入

[返回首页](../README.md) · [时间线操作](TIMELINE.md#cli-与-mcp) · [分发接口](DISTRIBUTION.md#cli-和-mcp)

网页、`frameflow` 命令行和 `frameflow-mcp` 共用本机工作台的任务与工程。先[启动服务](../README.md#从源码运行)，再在另一个终端运行客户端。下文的命令以仓库根目录、PowerShell 7 和 Windows 为例。Linux 与 macOS 使用对应的无扩展名程序。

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

### 连接工作台

同一个 `frameflow` 程序负责启动服务和执行客户端命令。直接运行或使用 `frameflow serve` 启动本地服务，在另一个终端运行下列命令。用 `frameflow --help` 查看完整列表。

```powershell
cargo build --locked --bins
$cli = ".\target\debug\frameflow.exe"
$env:FRAMEFLOW_URL = "http://127.0.0.1:8787"
& $cli health
& $cli list
& $cli timeline show
```

若使用解压的程序包，在包目录把 `$cli` 设为 `".\frameflow.exe"`，跳过构建命令。`health` 返回 `status` 和 `data_dir`。如果列表与网页不同，请检查端口。

### 导入、分析与试剪

把有权处理的素材命名为 `input.mp4`，配套的 UTF-8 台词文件命名为 `input.srt`。此例假设视频超过 30 秒，台词包含「灯塔」。`--rights-confirmed` 表示已核对该素材的处理授权。

```powershell
$video = & $cli import .\input.mp4 --rights-confirmed --title "海岬的一天" | ConvertFrom-Json
& $cli analyze $video.id --scene-threshold 0.24 --min-shot-seconds 0.45
& $cli get $video.id
```

`analyze` 和 `render` 会启动后台任务。重复运行 `get` 确认分析完成后再继续。若要重新分析已保存镜头方案的视频，先核对当前方案和 `updated_at`，用 `--expected-updated-at` 传入原值。镜头边界改变会清空旧的配素材方案。遇到 HTTP 409，请重新读取后核对版本。

```powershell
$p = & $cli timeline new $video.id --original | ConvertFrom-Json
$p = & $cli timeline apply $p.id $p.revision .\input.srt | ConvertFrom-Json
& $cli timeline suggest $p.id $p.revision '压缩到30秒，必留「灯塔」' --ripple |
  Out-File -Encoding utf8 proposal.json
& $cli timeline apply $p.id $p.revision proposal.json --dry-run
```

这里新建了工程并导入字幕。最后两步仅获取建议和预检。检查 `proposal.json` 后，去掉 `--dry-run` 才会应用试剪。要映射整句原稿、指定组、对比方案或撤销，请看[时间线 CLI 示例](TIMELINE.md#cli-与-mcp)。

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

模型分析使用 `study` 的 `--model-consent`，根据已有 Skill 写分镜使用 `plan-with-skill` 的同名选项。两者都需要先配置模型。仅在允许发送音频时使用 `--transcribe` 或 `--listen`。详见[模型和音频处理范围](CREATION.md#音频与隐私)。

### 封面和本地打包

`covers` 接受已裁成 3:4 或 4:3 的 JPG、PNG。下例的 `publish` 会创建本地素材包，供人工核对。仅对已取得发布授权的内容执行打包命令。

```powershell
& $cli covers $video.id --portrait .\3x4.jpg --landscape .\4x3.jpg
& $cli publish $video.id --platform douyin --rights-confirmed
```

实际上传用 `dispatch`，需要明确的素材授权及发布确认。`accounts` 查看账号，`deliveries` 查看队列和回执，`cancel-delivery` 取消尚未开始的任务。操作前请阅读[分发模式及确认范围](DISTRIBUTION.md)。

## MCP 与 HTTP

让 MCP 客户端以本仓库为工作目录，运行 `cargo run --locked --bin frameflow-mcp`，或直接启动编译好的 `frameflow-mcp`。协议是通过标准输入输出传输的逐行 JSON-RPC。导入时，文件路径必须能被 MCP 进程读取。

| 用途 | 工具与参数 |
| --- | --- |
| 服务和任务 | `health`、`list_tasks`、`get_task`、`import_video`、`resolve_douyin`、`analyze_video`、`render_video` |
| 本机节奏 | `measure_videos` 接受 `references` 和 `source`。核对后用 `save_video_skill` 保存 `rules`、`aspect`、`level`、`timing`、`markers` 和原序的 `references` |
| 模型分析和分镜 | `study_videos`、`plan_with_skill` 需要 `model_consent`。`list_video_skills` 列出可复用模板 |
| 剪辑与试剪 | `suggest_edit`、`edit_timeline`、`save_edit_trial`、`compare_edit_trials`，详见[操作格式](TIMELINE.md#本机接口) |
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
python tests/editor_groups.py $server
python tests/editor_groups_ui.py $server
python tests/episodes_ui.py $server
```

更多用例见 [tests](https://github.com/Freedy-FA/frameflow/tree/main/tests) 和 [CI 检查清单](https://github.com/Freedy-FA/frameflow/blob/main/.github/workflows/ci.yml)。`editor_speech.py` 和 `episode_workshop.py` 另需本地模型或试剪素材，具体参数见各脚本开头。
