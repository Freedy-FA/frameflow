# 一次请求在 frameflow 里怎样流转

[开发入口](../../AGENTS.md) · [按任务找文件和测试](MAP.md) · [时间线开发指南](EDITOR.md)

[Cargo.toml](../../Cargo.toml) 定义的 `frameflow` 包包含一个 Rust 库和两个可执行程序。没有单独的前端构建或数据库进程。先分清用户说的是原片任务、素材、分镜草稿、剪辑工程，还是从某一版导出的成片任务。

```text
浏览器    web/index.html → app.js、studio.js、editor.js → HTTP
CLI       src/bin/frameflow.rs → src/client.rs → HTTP
MCP       src/bin/frameflow-mcp.rs → src/client.rs → HTTP

本机服务  frameflow [serve] → src/lib.rs 的 serve → src/api.rs 的 router
          ├─ /api/tasks、/api/import 等 → TaskStore
          ├─ /api/materials、/api/stock → 素材与镜头方案
          └─ /api/studio → 编辑器、分镜、热点、分发
```

## 启动和排障

- [CLI 入口](../../src/bin/frameflow.rs)加载 dotenv 并解析参数。无参数和 `serve` 进入 [src/lib.rs](../../src/lib.rs) 的 `serve`。Windows 调试构建在独立线程解析 clap 参数，调整命令树后回测 `--help`、`--version` 和启动路径。`agent-skill` 和 MCP 的 `get_agent_skill` 可以离线读取内嵌指南。
- [配置](../../src/config.rs)的资料库优先级是 `FRAMEFLOW_DATA` → `VIDEO_WORKBENCH_DATA` → 运行目录的 `./data`。服务绑定 `127.0.0.1`。Windows 脚本可能复用已有实例或 release 程序。[三个脚本](../TRENDS.md#打开和选择栏目)默认端口为 8787、8788、8796，分别用不同目录。改了源码却没变化时先核对程序路径、端口和资料库。
- [src/api.rs](../../src/api.rs) 合并普通任务、[素材](../../src/api/materials.rs)和 [Studio](../../src/studio/mod.rs) 路由。Studio 中间件 `local` 检查本机 Host、存在时的同源 Origin 及 `X-Frameflow: studio`。遇到 403 先查请求，保留校验。`/api/health` 与静态资源在该中间件之外。
- `AppState` 持有配置、任务仓库和发布器。编辑器的 `Editor` 由 Axum `Extension` 注入，管理媒体缓存、工程写锁、导出作业与编码并发。锁只在进程内生效。启动会读取任务并处理上次中断的分析、渲染、打包和分发，手测不能借用用户正在写入的资料库。

手动看网页时，在**新终端**从仓库根目录运行下列命令。先按[开发入口](../../AGENTS.md)构建。示例假设 18787 空闲，若绑定失败就换端口。结束时用 Ctrl+C 停止自己启动的进程。

```powershell
$env:FRAMEFLOW_DATA = Join-Path ([IO.Path]::GetTempPath()) ("frameflow-" + [guid]::NewGuid())
$env:FRAMEFLOW_PORT = "18787"
$env:FRAMEFLOW_DATA
.\target\debug\frameflow.exe serve
```

另开终端，在仓库根目录执行。`status` 应为 `ok`，`data_dir_absolute` 应与上一步打印的目录一致。确认后再打开该端口的网页。临时目录由这次手测独占，前面的自动测试会自行清理各自的临时库。

```powershell
$env:FRAMEFLOW_URL = "http://127.0.0.1:18787"
.\target\debug\frameflow.exe health
```

## 数据归谁管

以下路径均相对服务端资料库。改序列化字段时，先写一个缺少新字段的旧记录测试，再按语义选择 `serde(default)`、别名或迁移。保留损坏记录，避免将读取错误降级成空库再写回。

| 对象 | 持久化位置 | 约束与原因 |
| --- | --- | --- |
| `VideoTask` 和 `Delivery` | `tasks.json`，文件在 `media/`、`analysis/`、`renders/`、`covers/`、`packages/` | [模型](../../src/models.rs)和 [TaskStore](../../src/store.rs) 负责。普通转码写 `rendered_path`，时间线导出创建新任务并写 `file_path`，`edit` 保存导出快照 |
| 配图或配视频素材 | `materials/<id>/material.json` 及媒体、缩略图 | [Pending](../../src/materials.rs) 经探测、制图再移入正式目录。素材 ID、原片任务 ID 与工程 ID 不可互换 |
| 剪辑工程和已保存试剪 | `timelines/<id>.json`、`timelines/trials/<id>.json` | [Project](../../src/studio/editor/timeline.rs) 保存时间线、历史、命名版本和私有批注。试剪单独保留输入与操作，详见[编辑写入链](EDITOR.md) |
| 续作和分镜草稿 | `episode-starts.json`、`excerpts.json`、`drafts/` | 常用起点只保存复用选项与来源，摘录指向原片。[草稿](../../src/studio/drafts.rs)的 `revision` 是 UUID，剪辑工程则用递增整数。草稿允许暂时不完整，合成时仍要验证。浏览器还保留当前分镜的 localStorage 状态 |
| 视频 Skill 与分析记录 | `skills.json`、`studies/` | 内置风格在 [studio/presets.json](../../src/studio/presets.json)。本机测量与外部模型分析分开。修改操作 Skill 不会改变视频模板 |
| 榜单快照 | `trends/` | [来源](../../src/studio/trends/sources.rs)解析数据，[服务](../../src/studio/trends/mod.rs)比较相邻榜单。`published` 是发布时间，`entered_at` 是本机发现时间。栏目和收藏由网页按浏览器来源保存 |
| 私有配置与账号 | `studio.private.json`、`publish-accounts.json`、`publish-profiles/` | 对网页只返回公开配置。保持账号隔离，勿把这些文件、`.env` 或真实媒体带进日志、测试、交接文档或发布包 |

## 写入与恢复

### 内置动画和插画

[内置视频 Skill](../../src/studio/presets.json) 用可选的 `material_pack` 关联素材。浏览模板、导出或导入 Markdown 都不会安装素材。只有显式入库时，[packs.rs](../../src/studio/skills/packs.rs) 才会把编译进程序的原件交给 [Pending::bundled](../../src/materials.rs)。该路径按固定 UUID 复用素材，先核对已有原件的内容。单件完成后才可见，安装中断可重试，不能用新版原件覆盖旧工程引用的编号。旧的 `/skills/example` 继续返回海岸插画数组。

[火柴人绘制脚本](../../tools/render_stickman.py) 只用于改画面。若本机有 Python、pycairo 和 Pillow，运行 `python tools/render_stickman.py tmp/poses --proof` 可看 18 张关键帧。另用 `python tools/render_stickman.py tmp/frames` 可生成六段动画和封面，需要 FFmpeg 的 libx264。两次都指定未使用的目录。编码器版本可能改变文件字节，构建程序直接使用仓库中的成品。修改镜长时核对 `LENGTHS`、缩略图取帧、预设时长和动作标记，再跑[素材包回归](MAP.md#选题和素材)。

### 任务和工程

1. **任务更新**　`TaskStore::save` 在写锁内比对 `updated_at`，`persist` 先写临时文件、重命名，再更新内存并通知等待者。客户端传回原始 `expected_updated_at`，不要经 JS 日期重新格式化而丢精度。耗时操作放锁外，需合并并发取消等改动时用 `update` 操作最新记录。检查 `resting_stage` 和 `invalidate_package`，避免修改文案或封面后仍提供旧发布包。
2. **重做分析**　[分析入口](../../src/api.rs)与[镜头方案](../../src/api/materials.rs)关联。切点变化会让旧镜头配对失效。保护用户已保存的 `shot_plan`，用双窗口用例验证旧页面提交被拒绝。
3. **导出幂等性**　[export](../../src/studio/editor/mod.rs) 先按可选 `request_id` 查历史，`Export::replay` 核对工程、版本、画幅和后续渲染。`register_export` 在写锁内再查一次，只有新建者启动编码。工程后来更新也应能取回原任务。同一请求重试用同一编号和参数，换画幅用新编号。省略编号表示独立导出。
4. **等待与恢复**　`TaskStore::status` 先订阅再读状态，用同一个截止时间等变化。`wait_timeout` 或取消 MCP 等待只结束等待。先按 `task_id` 续查，首个响应丢失则用 `request_id` 找回。`VideoTask::output_summary` 对带请求编号的时间线任务默认选 `file_path` 和快照画幅，客户端用 `original=true` 固定预览。续等转码时 `latest_render=true` 只选 `rendered_path` 与 `rendered_aspect`。两者共用任务状态，检查 `last_error`、`output_error` 和实际输出文件，不能只看 `ready`。错误处理见[接入说明](../DEVELOPMENT.md#agent-查询和等待任务)。
5. **分发**　普通 `publish_task` 生成本地包。`dispatch` 或带分发目标的 `produce` 可以触发真实上传。`distribution::Submit` 核对目标、文案与创作声明，尝试记录先落盘。重启后标记中断，回执未知时核对记录，禁止自动重发。浏览器测试用项目的本机模拟页和独立配置，详见[分发说明](../DISTRIBUTION.md)。

## 常见改动怎样做到各端一致

**给任务摘要加字段**　从 `VideoTask::summary` 和 `TaskSummary` 开始，跟到 `task_summaries`、`task_status`、`check_output`，再检查 `FrameflowClient::task_page` / `task_status` 和调用者。服务端和客户端共用 `TaskPage`、`TaskSummary`。新增字段要考虑旧服务可能省略它，避免把整份工程、分析帧或发布清单放入摘要。用 [agent_tasks.py](../../tests/agent_tasks.py) 对照列表、单任务和等待结果，[mcp_session.py](../../tests/mcp_session.py) 核对额外字段、分页和状态筛选。

**转码预览**　`start_render` 的文件名包含任务编号和本次转码 UUID。`VideoTask::render_id` 读取后者，允许修改文案后继续预览同一次转码。若变更命名规则，同步检查 `preview_video` 和两端的 `preview_url`。只读任务记录中的当前路径，过期编号返回 409。网页无参数预览继续跟随最新转码。

**增加客户端参数**　服务端请求类型与校验 → [src/client.rs](../../src/client.rs) 的 HTTP 参数和 `error_details` → CLI clap 定义、分派 → MCP 工具 schema、参数检查、会话处理、分派。需要等待的工具还要查 `waits.rs`。MCP 标准输出只写逐行 JSON-RPC，保留初始化会话与旧式调用的返回差异。按需更新 [DEVELOPMENT.md](../DEVELOPMENT.md) 和[操作指南](../../.agents/skills/frameflow/SKILL.md)。

**给网页加一个面板**　先找 [web/index.html](../../web/index.html) 的 `defer` 顺序和对应初始化函数。`app.js` 提供通用 `api`、`escapeHtml` 与任务刷新，`studio.js` 组装创作流程，`editor.js` 管理剪辑交互。新增脚本或样式还需在 Rust 的 `routes` / `assets` 中挂载并内嵌，检查加载顺序、转义和对应 UI 测试。更新 [CI](../../.github/workflows/ci.yml) 的 JS 检查，关键资源再看[解压验证](../../.github/workflows/release.yml)。重建并重启自己的服务后检查实际返回的资源。
