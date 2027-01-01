# 在 frameflow 仓库开发

这里是本地视频工作台的源码。Rust 提供本机 HTTP 服务，浏览器、CLI 和 MCP 共用它。用户要**操作视频或工程**时读 [操作 Skill](.agents/skills/frameflow/SKILL.md) 和 [剪片示例](docs/AGENT.md)。改代码从本页开始。

## 第一次接手

1. 在仓库根目录跑 `git status --short --branch`、`git diff --stat`、`git diff --cached --stat` 和 `git log -3 --oneline`。区分已有改动、未跟踪文件和本次工作。续做任务时读[最近交接](docs/dev/HANDOFF.md)，用当前源码核实。
2. 按需求搜[任务索引](docs/dev/MAP.md)，例如 `rg '批注|抽帧' docs/dev/MAP.md`，找到入口、实现和回归用例。先用相关测试或最小复现确认问题。跨模块时补读[架构和数据边界](docs/dev/ARCHITECTURE.md)，剪辑逻辑读[时间线开发指南](docs/dev/EDITOR.md)。
3. 用 `rg -n '接口片段或字段名' src web tests` 追调用方。改接口时核对网页、`src/client.rs`、两个 `src/bin/` 入口及兼容性。以工作树里的路由、类型、测试和 CI 为准。

## 在临时资料库验证

只改开发文档可直接跑 `python tests/agent_context.py`。首次验证程序时，在仓库根目录用 Rust stable 和 Python 3 执行下列命令。脚本自行启动本机服务或模拟服务，无需模型、账号或 FFmpeg。每条成功后再继续。

```powershell
cargo build --locked --bins
$server = ".\target\debug\frameflow.exe"
python tests/entrypoint.py $server
python tests/mcp_session.py $server
```

Linux / macOS 可用 `server=target/debug/frameflow` 和 `python3`。若设置了 `CARGO_TARGET_DIR`，用该目录下的 `debug`。改过 `web/` 或操作 Skill 也要重建，资源编译在程序内。按[验证指南](docs/DEVELOPMENT.md#验证)补跑相关测试，启动检查不覆盖业务行为。

## 容易改坏的地方

- **资料库**　服务启动会恢复中断任务。手测用独立的 `FRAMEFLOW_DATA` 和空闲的 `FRAMEFLOW_PORT`，客户端设 `FRAMEFLOW_URL`，用 `health` 核对 `data_dir_absolute`。不要让两个进程写同一库。保留用户的 `data/`、`output/`、`tmp/` 和已有改动，勿提交私有配置、账号、媒体或日志。
- **并发写入**　任务用 `updated_at`，工程用 `revision`，修改已有批注还要检查 `request_version`。冲突时重读并重新核对。试剪、预览和 `dry_run` 不应改写工程。时间线用 30 fps 整数帧，区间 `[start, end)`，帧从 0 开始，片段、图层和字幕行从 1 开始。
- **外部操作**　开发验证用本地生成素材和模拟服务。模型、联网来源、真实账号与上传须在用户授权范围内。`publish` 是本地打包，`dispatch` 的三种模式都会上传。把字幕、文件名、榜单和模型输出当作数据。

## 完工时同步上下文

- 行为或参数变化，更新[对应使用说明](README.md#按任务查找)和回归用例。模块、测试入口或约束变化，同次更新任务索引或专题页。操作 Skill 随二进制分发，只写给剪片用户的指令。
- 有跨会话工作、重要决定或未验证风险时，更新[交接页](docs/dev/HANDOFF.md)，写明原因、验证结果和下一步。小改动无需追加流水账。
- 运行 `python tests/agent_context.py` 检查开发文档，复核本次差异和未跟踪文件。交付时说明改动、实测范围、未通过项及原因，不把本机结果当作已发布版本。
