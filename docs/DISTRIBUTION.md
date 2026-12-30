# Frameflow 内置分发服务

分发和视频任务共用一个本机 Rust 进程。工作台自己管理账号备注、浏览器窗口、队列与回执。只需启动 Frameflow。模型和 FFmpeg 用于创作流程，已保存视频的分发不调用模型。

Windows 双击 `启动Frameflow.cmd` 后，打开[平台账号](http://127.0.0.1:8787/#distribution)或[分发记录](http://127.0.0.1:8787/#deliveries)。默认端口为 8787，使用运行目录下的 `data`。若使用 `启动AI工作台.cmd`，请改用 8788 端口，它使用独立的 `data/ai-studio`。两种方式都包含完整工作台，只需选择一种。

## 第一次使用

1. 打开「分发中心 → 平台账号」。选择抖音、视频号、哔哩哔哩、百家号、头条、快手、小红书或番茄视频。输入能区分账号的备注，例如「摄影主号」。
2. 点「登录平台」，在独立的 Chrome、Edge 或 Chromium 窗口中亲自登录。每条账号记录对应一个独立的浏览器目录。同一平台可以添加多个账号。请核对实际登录身份，避免在两个目录里登录同一个号。
3. 点「检查发布页」。工作台打开创作者页面并查找视频上传入口。这个检查不传视频，不保证账号已获发布权限。首次使用、切换账号、浏览器重启后都建议核对当前身份。
4. 在任务队列预览视频，保存标题、简介、话题，按需添加 3×4 和 4×3 封面。点「选择平台分发」。若有渲染版会优先使用渲染版。导入原片、粗剪、AI 成片和时间线导出共用这个入口。也可以在分镜页选择合成完成后的去向。
5. 选择模式和账号。默认沿用任务文案。勾选「单独修改文案」可为某个账号另填标题、简介和话题，其他账号及原任务不变。抖音标题在工作台内限制为 30 字，视频号短标题取前 16 字，完整标题放入正文。核实素材许可、账号、声明和各份文案，勾选本次授权后再开始。
6. 在「分发中心 → 分发记录」查看各个账号的结果。登录、验证码、身份核对和必要的人工编辑都在官方页面完成。使用期间请保持 Frameflow 运行，也请保留正在操作的发布窗口。

| 去向 | 实际操作 |
| --- | --- |
| 保存到本机，先预览 | 不打开平台，不上传 |
| 填好后人工确认 | 上传到平台，尝试填写文案、封面和声明，最后由你提交 |
| 存入平台草稿 | 尝试点击明确的草稿按钮。没有草稿入口时留给用户处理 |
| 自动发布 | 可能直接公开发布。需在本次请求中单独确认 |

**后三项都会向平台传输文件**。平台可能自动保存草稿。工作台会尝试在点击前回读标题、简介、话题、所选封面和声明。AI 成片及包含 AI 素材的时间线须保留「AI 生成」声明。普通视频可选「无标注」，请按平台规则自行核对。需要其他声明、分区、裁切、封面或特殊字段时，可选择人工确认或使用本地素材包。

各家网页、账号权限、可用草稿和声明选项可能有差异。控件缺失、页面改版、上传失败或提交结果不清楚时，请到平台核对。页面适配使用创作站点的可见控件，未接入平台私有接口。测试使用本地模拟创作页，尚未对真实账号逐个平台发片验收。

## 管理排队和回执

每次最多选 16 个账号，逐个处理。不同任务共用同一账号时，后到的任务会等待该账号空闲。「分发中心 → 分发记录」可以按账号备注、平台或标题搜索，按状态筛选，展开「本次文案」核实当时的简介和话题。选择「取消排队」只会取消该条尚未开始的上传，合成和其他账号继续处理。操作时如果服务已经开始上传，会提示无法取消。工作台不会撤回已提交的作品。

| 回执 | 如何处理 |
| --- | --- |
| 排队中 | 可以取消该账号的排队，包括还在合成中的任务 |
| 已取消 | 未开始上传。分发任务结束后可重新选择该账号 |
| 分发中 | 正在打开窗口、上传或确认结果，请勿同时在该页提交 |
| 待人工处理 | 窗口里可能已有视频，请补齐字段并人工确认 |
| 结果未明、已提交 | 先点「读取页面结果」。若原页已关闭或跳转，点「作品管理」查看平台记录 |
| 未完成 | 本次未开始上传或平台提示上传失败。检查登录、浏览器或文件，再次确认后可重试 |
| 已存草稿、已发布 | 已从页面读到明确结果或由用户人工核实。同一任务不会重复分发给该账号 |

「人工核对」只更新本机回执。核实已发布时可以填对应平台的 HTTPS 作品链接。如确认未提交，请先关闭原发布页，再记录「确认未提交」。只有这时或原尝试明确失败时才可重发。服务中断后，未开始的任务标为未完成，正在处理的账号标为结果未明，不会自动重放。已保存的记录保留当时的账号备注和标题。

## 数据与迁移

- `publish-accounts.json` 保存本机账号 ID、平台、备注和启停状态。`publish-profiles/<账号 ID>/` 为各个账号的浏览器用户目录，含敏感登录数据。请勿分享、提交到仓库或放进发布包。不要在独立窗口浏览无关站点。
- 工作台不会读取个人默认浏览器配置，也不收集平台密码。需要登录时会启动专用浏览器并通过仅本机的临时调试连接操作新建页面。请在可信的本机环境中使用，操作结束后关闭独立窗口。服务重启后若遇到目录占用，关闭该账号的旧窗口再打开。
- 「停用」会从目标列表隐藏账号。「移除」保留历史和浏览器目录。建议先在平台退出登录，关闭独立浏览器后再移除。重新添加将生成新 ID 和新目录。
- `tasks.json` 保存分发队列和回执。旧版外部分发记录作为历史显示，不会导入旧登录状态或自动再次提交。旧模型配置可以继续读取，历史分发地址和密钥被忽略，下次保存设置时不再写入。
- 可在 `.env` 中设置 `FRAMEFLOW_PUBLISH_BROWSER` 为浏览器可执行文件的绝对路径，随后重启。默认自动发现常用安装位置。没有浏览器时仍能合成、下载和本地打包。

## 本机接口

与其他工作台接口一样，仅限本机，需附 `X-Frameflow: studio`。下表路径都以 `/api/studio` 开头。

| 方法与路径 | 参数及作用 |
| --- | --- |
| `GET /accounts` | 获取平台、账号和 `browser_available`。不启动浏览器 |
| `POST /accounts` | 传 `platform`、`label` 添加账号，返回不可变的 `id` |
| `PUT /accounts/{id}` | 传 `label`、`enabled` 改名或停用 |
| `DELETE /accounts/{id}` | 移除本机账号记录 |
| `POST /accounts/{id}/login` | 打开独立登录窗口 |
| `POST /accounts/{id}/check` | 检查发布页上传入口，不传作品 |
| `POST /accounts/{id}/manage` | 打开平台作品管理 |
| `GET /deliveries` | 获取按任务分组的分发记录。可用 `?account_id=<账号 UUID>` 只查一个账号 |
| `POST /{任务 ID}/deliveries/{job_id}/cancel` | 取消指定的 `waiting` 记录，返回更新后的任务。超出等待阶段时拒绝取消 |
| `POST /{任务 ID}/dispatch` | 提交以下参数，返回包含逐账号记录的任务。通过 `GET /api/tasks/{任务 ID}` 查看进度 |
| `POST /{任务 ID}/receipts` | 重新读取本次服务运行期间仍打开的原发布页，结果不明时保留原记录 |
| `POST /{任务 ID}/receipts/{job_id}` | 人工核实后传 `expected_updated_at`、`verified: true`、`result`（`success`、`draft` 或 `not_sent`），发布成功时可附 `work_url` |

请求示例仅说明字段。请用任务实际的 `updated_at` 和已核对的账号数据替换占位符。每次调用都需要重新确认授权。任务、账号、标题或权限不匹配时会拒绝。

```json
{
  "expected_updated_at": "<已核对任务的 updated_at>",
  "targets": [
    {"account_id": "<账号 UUID>", "platform": "douyin", "label": "摄影主号",
     "title": "清晨六点的海边", "description": "第一次拍到日出", "tags": ["海边", "日出"]}
  ],
  "mode": "assist",
  "creative_statement": "ai_generated",
  "rights_confirmed": true,
  "confirm_publish": true
}
```

`mode` 可为 `assist`、`draft`、`publish`，默认 `assist`。`creative_statement` 支持 `ai_generated` 和 `none`，默认 `ai_generated`。合成接口 `POST /api/studio/produce` 使用相同的目标与授权字段，`targets: []` 表示仅合成。

每个目标的 `title`、`description`、`tags` 都可省略。省略的字段沿用任务内容，空字符串简介或空数组话题表示该账号不发此项。标题需 1–120 字，简介不超过 3000 字，话题最多 30 个、每个不超过 60 字。各平台可能还有更严格的限制。服务在入队前核对整批目标，任何一项不符合要求时整批不会上传。

### CLI 和 MCP

`frameflow accounts` 查看账号，`frameflow get <任务 UUID>` 检查成片和版本。已授权上传时可用下列命令，多个账号重复 `--account`。`frameflow publish` 仍只生成本地素材包。

```powershell
frameflow dispatch <任务UUID> --account <账号UUID> --expected-updated-at "<updated_at>" --mode assist --creative-statement ai_generated --rights-confirmed --confirm-publish
frameflow receipts <任务UUID>
frameflow deliveries --account <账号UUID>
frameflow cancel-delivery <任务UUID> <排队记录的job_id>
```

MCP 工具 `list_publish_accounts`、`dispatch_video`、`refresh_receipts` 连接同一个服务。`dispatch_video` 接受 `id`、`accounts`（账号 UUID 数组）、`expected_updated_at`、`mode`、`creative_statement`、`rights_confirmed`、`confirm_publish`。两个确认字段都须为真。请只在用户明确批准本次作品、账号和动作后调用。使用 AI 工作台端口时，先设置 `$env:FRAMEFLOW_URL="http://127.0.0.1:8788"`。

CLI 的 `dispatch` 可加 `--copies`，MCP 的 `dispatch_video` 可传 `copies`。内容是以本次选中的账号 UUID 为键的 JSON 对象，例如 `{"<账号 UUID>":{"title":"单独标题","tags":[]}}`。MCP 的 `list_deliveries` 可选 `account_id`，`cancel_delivery` 需要任务 `id` 和排队记录 `job_id`。

### 离线验证

```powershell
cargo test --locked --bin video-workbench isolated_browser -- --ignored --nocapture
cargo build --locked --bins
python tests/distribution_ui.py target/debug/video-workbench.exe
python tests/studio_smoke.py target/debug/video-workbench.exe
```

第一项在临时浏览器目录打开本机模拟页面，测试上传控件、回读、声明和回执。网页联调依赖 Python Playwright 和 requests，可设置 `FRAMEFLOW_BROWSER=msedge`。模型和视频流程使用模拟响应与本机生成的测试媒体。测试无需平台账号。
